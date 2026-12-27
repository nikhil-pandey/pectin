//! The session is opaque to software.h. One engine worker owns it until close.
//! VideoToolbox may run finished synchronously or from another thread.
#![allow(
    unsafe_code,
    reason = "late-bound VideoToolbox calls, pthread synchronization and retained C samples"
)]

use super::{CFRelease, Kept, free, kept_release, kept_retain, malloc};
use crate::software::{Deadline, MALFUNCTION, Time, Timing, decode_flags};
use crate::threads::{
    Condition, Mutex, pthread_cond_broadcast, pthread_cond_destroy, pthread_cond_init,
    pthread_mutex_destroy, pthread_mutex_init, pthread_mutex_lock, pthread_mutex_unlock,
};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

type Object = *const c_void;
type Context = *mut c_void;

#[cfg(target_vendor = "apple")]
type Key = u64;
#[cfg(not(target_vendor = "apple"))]
type Key = u32;

#[derive(Default)]
#[repr(C)]
struct Timeval {
    seconds: i64,
    #[cfg(target_vendor = "apple")]
    micros: i32,
    #[cfg(not(target_vendor = "apple"))]
    micros: i64,
}

// SAFETY: libSystem and CoreFoundation are already linked by the Metal bundle.
// The dictionary callback records are opaque and passed only by address.
unsafe extern "C" {
    fn dlsym(handle: Context, name: *const c_char) -> Context;
    fn pthread_key_create(key: *mut Key, destructor: Option<unsafe extern "C" fn(Context)>) -> i32;
    fn pthread_setspecific(key: Key, value: Object) -> i32;
    fn pthread_getspecific(key: Key) -> Context;
    fn pthread_cond_timedwait(
        change: *mut Condition,
        lock: *mut Mutex,
        until: *const Deadline,
    ) -> i32;
    fn gettimeofday(now: *mut Timeval, zone: Context) -> i32;
    fn CFRetain(value: Object) -> Object;
    fn CFDictionaryCreate(
        allocator: Object,
        keys: *const Object,
        values: *const Object,
        count: isize,
        key_callbacks: Object,
        value_callbacks: Object,
    ) -> Object;
    static kCFBooleanTrue: Object;
    static kCFBooleanFalse: Object;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
}

// VTDecompressionSession.h and CMBlockBuffer.h both use four-byte packing.
// The block source is built on the stack because its pointers are unaligned.
#[repr(C, packed(4))]
struct Callback {
    finished: unsafe extern "C" fn(Context, Context, i32, u32, Object, Time, Time),
    context: Context,
}

#[repr(C, packed(4))]
struct BlockSource {
    version: u32,
    allocate: Option<unsafe extern "C" fn(Context, usize) -> Context>,
    free: unsafe extern "C" fn(Context, Context, usize),
    context: Context,
}

// Match the independent SDK checks in tests/hevc/software_layout.c.
const _: () = {
    assert!(size_of::<Callback>() == 16 && align_of::<Callback>() == 4);
    assert!(offset_of!(Callback, finished) == 0 && offset_of!(Callback, context) == 8);
    assert!(size_of::<BlockSource>() == 28 && align_of::<BlockSource>() == 4);
    assert!(offset_of!(BlockSource, version) == 0 && offset_of!(BlockSource, allocate) == 4);
    assert!(offset_of!(BlockSource, free) == 12 && offset_of!(BlockSource, context) == 20);
    assert!(size_of::<Timeval>() == 16 && offset_of!(Timeval, micros) == 8);
};

fn symbol(name: &CStr) -> Option<Context> {
    // <dlfcn.h> uses different pseudo-handles on dyld and glibc.
    #[cfg(target_vendor = "apple")]
    let default = (-2_isize) as Context;
    #[cfg(not(target_vendor = "apple"))]
    let default = null_mut();
    // SAFETY: RTLD_DEFAULT searches the process for this terminated name.
    let address = unsafe { dlsym(default, name.as_ptr()) };
    (!address.is_null()).then_some(address)
}

// Keep each dlsym spelling beside its SDK prototype. Only function addresses
// are callable. The three data exports are addresses of CFStringRef globals.
macro_rules! framework {
    ($($name:ident($($arg:ty),*) $(-> $result:ty)?;)+) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $result)?,)+
            enable: *const Object,
            using: *const Object,
            reset: *const Object,
            making: Key,
        }

        impl Api {
            fn load() -> Option<Self> {
                Some(Self {
                    $($name: {
                        let name = const {
                            let bytes = concat!(stringify!($name), "\0").as_bytes();
                            match CStr::from_bytes_with_nul(bytes) {
                                Ok(name) => name,
                                Err(_) => panic!("invalid VideoToolbox symbol"),
                            }
                        };
                        let address = symbol(name)?;
                        // SAFETY: The named system export has this C signature.
                        // The frameworks remain loaded while their provider is registered.
                        unsafe { core::mem::transmute::<Context, unsafe extern "C" fn($($arg),*) $(-> $result)?>(address) }
                    },)+
                    enable: symbol(c"kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder")?.cast(),
                    using: symbol(c"kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder")?.cast(),
                    reset: symbol(c"kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding")?.cast(),
                    making: 0,
                })
            }
        }
    };
}

framework! {
    VTDecompressionSessionCreate(Object, Object, Object, Object, *const Callback, *mut Object) -> i32;
    VTDecompressionSessionDecodeFrame(Object, Object, u32, Context, *mut u32) -> i32;
    VTDecompressionSessionWaitForAsynchronousFrames(Object) -> i32;
    VTDecompressionSessionInvalidate(Object);
    VTSessionCopyProperty(Object, Object, Object, *mut Object) -> i32;
    CMVideoFormatDescriptionCreateFromHEVCParameterSets(
        Object, usize, *const *const u8, *const usize, i32, Object, *mut Object
    ) -> i32;
    CMBlockBufferCreateWithMemoryBlock(
        Object, Context, usize, Object, *const BlockSource, usize, usize, u32, *mut Object
    ) -> i32;
    CMSampleBufferCreateReady(
        Object, Object, Object, isize, isize, *const Timing, isize, *const usize, *mut Object
    ) -> i32;
    CMSetAttachment(Object, Object, Object, u32);
}

static API: AtomicPtr<Api> = AtomicPtr::new(null_mut());

fn api() -> Option<&'static Api> {
    // SAFETY: Only a complete table can be published and it is immutable for
    // the life of the process. The acquire pairs with publication in mhs_resolve.
    unsafe { API.load(Ordering::Acquire).as_ref() }
}

// SAFETY: This is software.h's no-argument resolver, called after dyld adds
// VideoToolbox. A missing symbol leaves resolution retryable.
#[unsafe(no_mangle)]
extern "C" fn mhs_resolve() -> bool {
    if api().is_some() {
        return true;
    }
    let Some(mut functions) = Api::load() else {
        return false;
    };
    // Keep dlsym outside the lock. Publish the table and recursion key together
    // since provider factories can run on other threads as soon as we register.
    static mut TABLE: MaybeUninit<Api> = MaybeUninit::uninit();
    // Darwin pthread/pthread.h initializes the signature using _PTHREAD_MUTEX_SIG_init
    // from pthread/pthread_impl.h. software_parity.c verifies the actual initializer.
    #[cfg(target_vendor = "apple")]
    static mut LOCK: Mutex = [0x32aaaba7, 0, 0, 0, 0, 0, 0, 0];
    #[cfg(not(target_vendor = "apple"))]
    static mut LOCK: Mutex = [0; 8];
    // SAFETY: LOCK has a stable address. Only the first successful resolver
    // writes TABLE. The release store makes all its fields visible at once.
    unsafe {
        let lock = &raw mut LOCK;
        if pthread_mutex_lock(lock) != 0 {
            return false;
        }
        // The ARM64e bundle adapter cannot handle compiler thread-local storage.
        if api().is_none() && pthread_key_create(&mut functions.making, None) == 0 {
            let table = (&raw mut TABLE).cast::<Api>();
            table.write(functions);
            API.store(table, Ordering::Release);
        }
        pthread_mutex_unlock(lock);
    }
    api().is_some()
}

// SAFETY: This matches the recursion check used by both provider factories.
#[unsafe(no_mangle)]
extern "C" fn mhs_making() -> bool {
    api().is_some_and(|vt| {
        // SAFETY: The published key remains live. Only its nullness is observed.
        !unsafe { pthread_getspecific(vt.making) }.is_null()
    })
}

struct Session {
    vt: &'static Api,
    session: Object,
    format: Object,
    lock: Mutex,
    change: Condition,
    number: u64,
    owed: *mut Kept,
}

/// # Safety
/// The session and sample are the contexts supplied to Create and DecodeFrame.
/// Both are live until this callback releases its reference or close drains it.
/// A non-null image must be retainable for the duration of the callback.
unsafe extern "C" fn finished(
    context: Context,
    source: Context,
    status: i32,
    _: u32,
    image: Object,
    _: Time,
    _: Time,
) {
    let s = context.cast::<Session>();
    let k = source.cast::<Kept>();
    // SAFETY: The session mutex serializes this callback with take and the
    // rejection path. Never borrow the whole sample while other owners use it.
    unsafe {
        let lock = &raw mut (*s).lock;
        pthread_mutex_lock(lock);
        let first = !(*k).done;
        if first {
            (*k).image = if image.is_null() {
                null_mut()
            } else {
                CFRetain(image).cast_mut()
            };
            (*k).status = status;
            (*k).done = true;
            pthread_cond_broadcast(&raw mut (*s).change);
        }
        pthread_mutex_unlock(lock);
        if first {
            kept_release(k);
        }
    }
}

/// # Safety
/// CoreMedia returns the block's one retained sample exactly once at disposal.
unsafe extern "C" fn unkeep(context: Context, _: Context, _: usize) {
    // SAFETY: The block owns this reference independently of the callback.
    unsafe { kept_release(context.cast()) };
}

/// # Safety
/// The worker lends a live sample and its immutable parameter sets. Attributes
/// may be null or a live dictionary. Close the returned session exactly once.
// SAFETY: The opaque pointer and nullable dictionary follow software.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhs_open(first: *const Kept, attributes: Object) -> *mut Session {
    static NUMBERS: AtomicU64 = AtomicU64::new(0);
    let Some(vt) = api() else {
        return null_mut();
    };
    // SAFETY: Only immutable initialized fields of the retained snapshot are read.
    let sets = unsafe { (*first).sets };
    if sets.is_null() {
        return null_mut();
    }
    // SAFETY: malloc provides the alignment and size of the opaque session.
    let s = unsafe { malloc(size_of::<Session>()).cast::<Session>() };
    if s.is_null() {
        return null_mut();
    }
    // SAFETY: The allocation is exclusive, initialized in its final location,
    // and published to VideoToolbox only after both pthread objects are ready.
    unsafe {
        s.write(Session {
            vt,
            session: null(),
            format: null(),
            lock: [0; 8],
            change: [0; 6],
            number: NUMBERS.fetch_add(1, Ordering::SeqCst).wrapping_add(1),
            owed: null_mut(),
        });
        if pthread_mutex_init(&raw mut (*s).lock, null()) != 0 {
            free(s.cast());
            return null_mut();
        }
        if pthread_cond_init(&raw mut (*s).change, null()) != 0 {
            pthread_mutex_destroy(&raw mut (*s).lock);
            free(s.cast());
            return null_mut();
        }
    }
    // SAFETY: The dictionary copies one key and value. The parameter-set
    // arrays belong to the first sample, which outlives format creation.
    let (specification, mut status) = unsafe {
        let key = *vt.enable;
        let disabled = kCFBooleanFalse;
        let dictionary = CFDictionaryCreate(
            null(),
            &key,
            &disabled,
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        if dictionary.is_null() {
            mhs_close(s);
            return null_mut();
        }
        // Apple supplies an hvc1 decoder that also accepts sets within samples.
        let status = (vt.CMVideoFormatDescriptionCreateFromHEVCParameterSets)(
            null(),
            (*sets).count as usize,
            (&raw const (*sets).nal).cast(),
            (&raw const (*sets).size).cast(),
            (*first).length as i32,
            null(),
            &raw mut (*s).format,
        );
        (dictionary, status)
    };
    let callback = Callback {
        finished,
        context: s.cast(),
    };
    // SAFETY: Create copies the callback record. Its context remains stable
    // until wait and invalidate have quiesced callbacks in mhs_close.
    unsafe {
        pthread_setspecific(vt.making, s.cast());
        if status == 0 {
            status = (vt.VTDecompressionSessionCreate)(
                null(),
                (*s).format,
                specification,
                attributes,
                &callback,
                &raw mut (*s).session,
            );
        }
        pthread_setspecific(vt.making, null());
        CFRelease(specification);
    }
    // SAFETY: CopyProperty is called only for a created session. Both the copied
    // value and any partially initialized session are released exactly once.
    unsafe {
        let mut hardware = null();
        if status == 0
            && (vt.VTSessionCopyProperty)((*s).session, *vt.using, null(), &mut hardware) == 0
            && hardware == kCFBooleanTrue
        {
            status = -1;
        }
        if !hardware.is_null() {
            CFRelease(hardware);
        }
        if status != 0 {
            mhs_close(s);
            return null_mut();
        }
    }
    s
}

/// # Safety
/// The worker owns the session and lends a live sample once per session, in
/// decode order (software.h). Any previous session using it must already be
/// closed. Its bytes remain immutable through block disposal.
// SAFETY: This matches the submission entry point in software.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhs_give(s: *mut Session, k: *mut Kept, hidden: bool, reset: bool) {
    // SAFETY: The previous session is quiescent. Any untaken image still owns
    // a retain. The new callback is not registered until DecodeFrame.
    let (vt, time, size) = unsafe {
        if !(*k).image.is_null() {
            CFRelease((*k).image);
        }
        (*k).image = null_mut();
        (*k).done = false;
        (*k).given = (*s).number;
        ((*s).vt, Timing::new((*k).number), (*k).size)
    };
    let owner = BlockSource {
        version: 0,
        allocate: None,
        free: unkeep,
        context: k.cast(),
    };
    let mut block = null();
    let mut sample = null();
    // SAFETY: kept_new places size bytes after the header. CoreMedia copies the
    // block source and timing, and unkeep balances the block's extra reference.
    let mut status = unsafe {
        kept_retain(k);
        let result = (vt.CMBlockBufferCreateWithMemoryBlock)(
            null(),
            k.add(1).cast(),
            size,
            null(),
            &owner,
            0,
            size,
            0,
            &mut block,
        );
        if result != 0 {
            kept_release(k);
            result
        } else {
            (vt.CMSampleBufferCreateReady)(
                null(),
                block,
                (*s).format,
                1,
                1,
                &time,
                1,
                &size,
                &mut sample,
            )
        }
    };
    // SAFETY: The block and callback own independent references. Decode may
    // complete inline before returning. The worker still holds its own sample.
    unsafe {
        if status == 0 && reset {
            (vt.CMSetAttachment)(sample, *vt.reset, kCFBooleanTrue, 1);
        }
        kept_retain(k);
        if status == 0 {
            status = (vt.VTDecompressionSessionDecodeFrame)(
                (*s).session,
                sample,
                decode_flags(hidden),
                k.cast(),
                null_mut(),
            );
        }
    }
    if status != 0 {
        // SAFETY: A rejected decode might still call finished. Under the same
        // lock, claim its reference only if the callback has not consumed it.
        unsafe {
            let lock = &raw mut (*s).lock;
            pthread_mutex_lock(lock);
            if !(*k).done {
                (*k).done = true;
                (*k).status = status;
                (*k).later = (*s).owed;
                (*s).owed = k;
            }
            pthread_mutex_unlock(lock);
        }
    }
    // SAFETY: Release only the references returned by the two create calls.
    unsafe {
        if !sample.is_null() {
            CFRelease(sample);
        }
        if !block.is_null() {
            CFRelease(block);
        }
    }
}

/// # Safety
/// The worker holds the session and a sample submitted to it, and lends a
/// disjoint writable status slot. It takes ownership of any returned image.
// SAFETY: This is software.h's blocking image transfer.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhs_take(s: *mut Session, k: *mut Kept, status: *mut i32) -> Context {
    // SAFETY: The callback updates these sample fields under the same mutex.
    // Timed wait releases and reacquires the mutex, reusing the same deadline.
    unsafe {
        let lock = &raw mut (*s).lock;
        pthread_mutex_lock(lock);
        if !(*k).done {
            let mut now = Timeval::default();
            gettimeofday(&mut now, null_mut());
            let until = Deadline::new(now.seconds, now.micros);
            while !(*k).done && pthread_cond_timedwait(&raw mut (*s).change, lock, &until) == 0 {}
        }
        if !(*k).done {
            pthread_mutex_unlock(lock);
            ((*s).vt.VTDecompressionSessionWaitForAsynchronousFrames)((*s).session);
            pthread_mutex_lock(lock);
        }
        let mut image = null_mut();
        if (*k).done {
            status.write((*k).status);
            image = (*k).image;
            (*k).image = null_mut();
        } else {
            status.write(MALFUNCTION);
        }
        pthread_mutex_unlock(lock);
        image
    }
}

/// # Safety
/// The sole worker transfers a session from open. No other worker call may
/// overlap close. Only VideoToolbox callbacks may still be in flight.
// SAFETY: The opaque handle follows the destruction contract in software.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhs_close(s: *mut Session) {
    // SAFETY: Wait and invalidate before destroying the callback context.
    // Each non-null session and format is owned by its create call.
    unsafe {
        let vt = (*s).vt;
        if !(*s).session.is_null() {
            (vt.VTDecompressionSessionWaitForAsynchronousFrames)((*s).session);
            (vt.VTDecompressionSessionInvalidate)((*s).session);
            CFRelease((*s).session);
        }
        if !(*s).format.is_null() {
            CFRelease((*s).format);
        }
    }
    // SAFETY: Callbacks have stopped. Each owed entry owns the reference
    // reserved for its callback and both pthread objects are idle.
    unsafe {
        while !(*s).owed.is_null() {
            let k = (*s).owed;
            (*s).owed = (*k).later;
            kept_release(k);
        }
        pthread_cond_destroy(&raw mut (*s).change);
        pthread_mutex_destroy(&raw mut (*s).lock);
        free(s.cast());
    }
}
