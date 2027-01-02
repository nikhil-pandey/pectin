//! Process-local software decoder framework from tests/hevc/software_framework.c at 55bfa30b.
//! The process exports the exact dlsym names. All mock calls use the Rust ABI.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    reason = "Match CoreFoundation, CoreMedia and VideoToolbox spellings"
)]

use super::{BlockSource, Callback, Context, INITIAL_LOCK, Kept, Object, Time, Timing, making};
use crate::{Observations, Responses};
use core::ptr::null;
use core::slice;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{LazyLock, Mutex};
use std::thread;

#[repr(C)]
struct Initializer {
    bytes: *const u8,
    length: usize,
}

// SAFETY: the pthread header probe supplies static storage and sizeof(pthread_mutex_t).
unsafe extern "C" {
    static software_mutex_initializer: Initializer;
}

#[derive(Default)]
struct Script {
    reply: Responses,
    picture: *mut Kept,
    callback: Option<Callback>,
    owner: Option<BlockSource>,
    pending: bool,
    waits: u32,
    resets: u32,
    invalidations: u32,
}

// SAFETY: The single workload holds the sample and session through the last
// callback. Only joined workers can access them from another thread. The
// decoder protects result fields with its own session lock.
unsafe impl Send for Script {}

static SCRIPT: LazyLock<Mutex<Script>> = LazyLock::new(Mutex::default);

static SPECIFICATION: AtomicU32 = AtomicU32::new(0);
static FORMAT: AtomicU32 = AtomicU32::new(0);
static SESSION: AtomicU32 = AtomicU32::new(0);
static BLOCK: AtomicU32 = AtomicU32::new(0);
static SAMPLE: AtomicU32 = AtomicU32::new(0);
static IMAGE: AtomicU32 = AtomicU32::new(0);
static ATTRIBUTES: AtomicU32 = AtomicU32::new(0);
static YES: AtomicU32 = AtomicU32::new(0);
static NO: AtomicU32 = AtomicU32::new(0);
static ENABLE: AtomicU32 = AtomicU32::new(0);
static USING_HARDWARE: AtomicU32 = AtomicU32::new(0);
static RESET: AtomicU32 = AtomicU32::new(0);

pub(super) const kCFBooleanTrue: Object = (&raw const YES).cast();
pub(super) const kCFBooleanFalse: Object = (&raw const NO).cast();
pub(super) static kCFTypeDictionaryKeyCallBacks: u8 = 1;
pub(super) static kCFTypeDictionaryValueCallBacks: u8 = 2;

// SAFETY: This isolated test defines the three CFStringRef globals once.
// dlsym returns the address of each pointer, distinct from its object.
#[unsafe(no_mangle)]
static kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: &AtomicU32 = &ENABLE;
// SAFETY: This executable owns the property key and its backing object.
#[unsafe(no_mangle)]
static kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder: &AtomicU32 =
    &USING_HARDWARE;
// SAFETY: This executable owns the attachment key and its backing object.
#[unsafe(no_mangle)]
static kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding: &AtomicU32 = &RESET;

pub(super) fn check_keys(api: &super::Api) {
    assert_eq!(
        api.enable,
        (&raw const kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder).cast()
    );
    assert_eq!(
        api.using,
        (&raw const kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder).cast()
    );
    assert_eq!(
        api.reset,
        (&raw const kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding).cast()
    );
}

fn address(object: &'static AtomicU32) -> Object {
    core::ptr::from_ref(object).cast()
}

pub(crate) fn image() -> Context {
    address(&IMAGE).cast_mut()
}

pub(crate) fn attributes() -> Object {
    address(&ATTRIBUTES)
}

/// # Safety
/// The sample must stay live until close. The previous session must have
/// drained all callbacks before the script is replaced.
pub(crate) unsafe fn script(picture: *mut Kept, reply: Responses) {
    let expected = INITIAL_LOCK;
    // SAFETY: The C layout check bounds the native initializer by 64 bytes.
    // All words of the decoder's independent constant are initialized.
    let (initial, storage) = unsafe {
        let native = &software_mutex_initializer;
        (
            slice::from_raw_parts(native.bytes, native.length),
            slice::from_raw_parts(expected.as_ptr().cast::<u8>(), native.length),
        )
    };
    assert_eq!(initial, storage);
    *SCRIPT.lock().unwrap() = Script {
        reply,
        picture,
        ..Script::default()
    };
}

pub(crate) fn observe() -> Observations {
    let state = SCRIPT.lock().unwrap();
    Observations {
        waits: state.waits,
        resets: state.resets,
        invalidations: state.invalidations,
        specification: SPECIFICATION.load(SeqCst),
        yes: YES.load(SeqCst),
        no: NO.load(SeqCst),
        format: FORMAT.load(SeqCst),
        session: SESSION.load(SeqCst),
        sample: SAMPLE.load(SeqCst),
        block: BLOCK.load(SeqCst),
        image: IMAGE.load(SeqCst),
    }
}

fn retain(value: &'static AtomicU32) -> Object {
    value.fetch_add(1, SeqCst);
    address(value)
}

/// # Safety
/// The object must be one of this executable's static counters.
pub(crate) unsafe fn CFRetain(value: Object) -> Object {
    // SAFETY: The mock only hands out aligned, process-lifetime counters.
    retain(unsafe { &*value.cast::<AtomicU32>() })
}

/// # Safety
/// The caller owns a retain on this mock object. The last block release
/// also returns CoreMedia's independent reference to the sample.
pub(crate) unsafe fn CFRelease(value: Object) {
    // SAFETY: The object remains allocated at zero references.
    let before = unsafe { (*value.cast::<AtomicU32>()).fetch_sub(1, SeqCst) };
    assert_ne!(before, 0);
    if value == address(&BLOCK) && before == 1 {
        let owner = SCRIPT.lock().unwrap().owner.take().unwrap();
        let picture = owner.context.cast::<Kept>();
        // SAFETY: The copied source owns this sample and its trailing bytes.
        // The mutex is released before returning the reference to the decoder.
        unsafe { (owner.free)(owner.context, picture.add(1).cast(), (*picture).size) };
    }
}

/// # Safety
/// The decoder lends two arrays of count entries for this call.
pub(super) unsafe fn CFDictionaryCreate(
    allocator: Object,
    keys: *const Object,
    values: *const Object,
    count: isize,
    key_callbacks: Object,
    value_callbacks: Object,
) -> Object {
    assert!(allocator.is_null() && count == 1);
    // SAFETY: There is one complete entry in each array.
    let entry = unsafe { (*keys, *values) };
    assert_eq!(entry, (address(&ENABLE), address(&NO)));
    assert_eq!(
        key_callbacks,
        (&raw const kCFTypeDictionaryKeyCallBacks).cast()
    );
    assert_eq!(
        value_callbacks,
        (&raw const kCFTypeDictionaryValueCallBacks).cast()
    );
    retain(&SPECIFICATION)
}

/// # Safety
/// The first sample owns the borrowed NAL ranges. The output slot is writable.
// SAFETY: Unique CMFormatDescription.h export for the decoder's dlsym lookup.
#[unsafe(no_mangle)]
pub(super) unsafe fn CMVideoFormatDescriptionCreateFromHEVCParameterSets(
    allocator: Object,
    count: usize,
    sets: *const *const u8,
    sizes: *const usize,
    length: i32,
    extensions: Object,
    out: *mut Object,
) -> i32 {
    assert!(!making() && allocator.is_null() && extensions.is_null() && length == 1);
    assert_eq!(count, 1);
    // SAFETY: The one retained range and its size are live throughout creation.
    unsafe {
        assert_eq!(*sizes, 3);
        assert_eq!(slice::from_raw_parts(*sets, 3), [64, 1, 0]);
    }
    let status = SCRIPT.lock().unwrap().reply.format;
    if status == 0 {
        // SAFETY: Only a successful create transfers the reference to out.
        unsafe { out.write(retain(&FORMAT)) };
    }
    status
}

/// # Safety
/// The decoder supplies a packed callback record, a context live through
/// invalidation and an exclusive output slot.
// SAFETY: Unique VTDecompressionSession.h export in this executable.
#[unsafe(no_mangle)]
pub(super) unsafe fn VTDecompressionSessionCreate(
    allocator: Object,
    format: Object,
    specification: Object,
    attributes: Object,
    record: *const Callback,
    out: *mut Object,
) -> i32 {
    assert!(allocator.is_null() && making());
    assert_eq!(
        (format, specification),
        (address(&FORMAT), address(&SPECIFICATION))
    );
    let status = SCRIPT.lock().unwrap().reply.session;
    assert_eq!(
        attributes,
        if status == 0 {
            self::attributes()
        } else {
            null()
        }
    );
    thread::spawn(|| assert!(!making())).join().unwrap();
    if status == 0 {
        // SAFETY: Copy the stack record before returning to the decoder.
        unsafe {
            SCRIPT.lock().unwrap().callback = Some(record.read());
            out.write(retain(&SESSION));
        }
    }
    status
}

/// # Safety
/// The session is live and out accepts a retained property.
// SAFETY: Unique VTSession.h export in this executable.
#[unsafe(no_mangle)]
pub(super) unsafe fn VTSessionCopyProperty(
    session: Object,
    key: Object,
    allocator: Object,
    out: *mut Object,
) -> i32 {
    assert!(!making() && allocator.is_null());
    assert_eq!(
        (session, key),
        (address(&SESSION), address(&USING_HARDWARE))
    );
    let reply = SCRIPT.lock().unwrap().reply;
    if reply.property == 0 {
        // SAFETY: The caller receives exactly one boolean retain on success.
        unsafe { out.write(retain(if reply.hardware { &YES } else { &NO })) };
    }
    reply.property
}

/// # Safety
/// The decoder lends its sample, storage descriptor and writable output
/// slot. On success the source owns one sample reference until free.
// SAFETY: Unique CMBlockBuffer.h export in this executable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments, reason = "Mirror the CoreMedia signature")]
pub(super) unsafe fn CMBlockBufferCreateWithMemoryBlock(
    allocator: Object,
    bytes: Context,
    size: usize,
    storage: Object,
    source: *const BlockSource,
    offset: usize,
    length: usize,
    flags: u32,
    out: *mut Object,
) -> i32 {
    assert!(allocator.is_null() && storage.is_null() && offset == 0 && flags == 0);
    assert_eq!(size, length);
    let mut state = SCRIPT.lock().unwrap();
    let picture = state.picture;
    // SAFETY: The worker retains the header and trailing bytes. Read the
    // packed source by value so unaligned pointer fields are never borrowed.
    let owner = unsafe {
        assert_eq!(bytes, picture.add(1).cast());
        assert_eq!(size, (*picture).size);
        assert_eq!((*picture).refs.load(SeqCst), 2);
        source.read()
    };
    let allocate = owner.allocate;
    assert!(owner.version == 0 && allocate.is_none());
    // BlockSource::free is a non-null function pointer.
    assert!(owner.context == picture.cast());
    if state.reply.block == 0 {
        state.owner = Some(owner);
        // SAFETY: This successful block creation transfers one reference.
        unsafe { out.write(retain(&BLOCK)) };
    }
    state.reply.block
}

/// # Safety
/// The decoder supplies one packed timing record, one sample size and a
/// writable result slot. The picture remains live through this call.
// SAFETY: Unique CMSampleBuffer.h export in this executable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments, reason = "Mirror the CoreMedia signature")]
pub(super) unsafe fn CMSampleBufferCreateReady(
    allocator: Object,
    block: Object,
    format: Object,
    count: isize,
    timings: isize,
    time: *const Timing,
    sizes_count: isize,
    sizes: *const usize,
    out: *mut Object,
) -> i32 {
    assert!(allocator.is_null());
    assert_eq!((block, format), (address(&BLOCK), address(&FORMAT)));
    assert_eq!((count, timings, sizes_count), (1, 1, 1));
    let state = SCRIPT.lock().unwrap();
    // SAFETY: The decoder owns both input slots and the immutable header
    // fields. The SDK layout has 72 initialized bytes without padding.
    let (number, actual) = unsafe {
        assert_eq!(*sizes, (*state.picture).size);
        (
            (*state.picture).number,
            slice::from_raw_parts(time.cast::<u8>(), 72),
        )
    };
    // Only the presentation timestamp is valid. Build its bytes independently
    // of Timing::new, including the signed value for numbers above i64::MAX.
    let mut expected = [0; 72];
    expected[24..32].copy_from_slice(&(number as i64).to_ne_bytes());
    expected[32..36].copy_from_slice(&1000_i32.to_ne_bytes());
    expected[36..40].copy_from_slice(&1_u32.to_ne_bytes());
    assert_eq!(actual, expected);
    if state.reply.sample == 0 {
        // SAFETY: The successful call transfers one reference to the decoder.
        unsafe { out.write(retain(&SAMPLE)) };
    }
    state.reply.sample
}

// SAFETY: Unique CMAttachment.h export. Only opaque pointer identities are checked.
#[unsafe(no_mangle)]
pub(super) fn CMSetAttachment(sample: Object, key: Object, value: Object, mode: u32) {
    assert_eq!((sample, key), (address(&SAMPLE), address(&RESET)));
    assert_eq!((value, mode), (address(&YES), 1));
    SCRIPT.lock().unwrap().resets += 1;
}

/// # Safety
/// An open session and a submitted sample must remain alive until the
/// callback returns, including when delivery follows a rejected decode.
pub(crate) unsafe fn complete() {
    let (finished, context, picture, reply) = {
        let state = SCRIPT.lock().unwrap();
        let callback = state.callback.as_ref().unwrap();
        (
            callback.finished,
            callback.context,
            state.picture,
            state.reply,
        )
    };
    let output = if reply.hidden {
        null()
    } else {
        address(&IMAGE)
    };
    // SAFETY: No mock lock is held across the copied framework callback.
    // The decoder's callback reference protects the sample during delivery.
    unsafe {
        finished(
            context,
            picture.cast(),
            reply.callback,
            0,
            output,
            Time::default(),
            Time::default(),
        )
    };
}

/// # Safety
/// The script owns the submitted sample until after the worker joins or
/// asynchronous delivery drains during wait. The decoder owns the session.
// SAFETY: Unique VTDecompressionSession.h export in this executable.
#[unsafe(no_mangle)]
pub(super) unsafe fn VTDecompressionSessionDecodeFrame(
    session: Object,
    sample: Object,
    flags: u32,
    source: Context,
    info: *mut u32,
) -> i32 {
    assert_eq!((session, sample), (address(&SESSION), address(&SAMPLE)));
    let (picture, reply) = {
        let state = SCRIPT.lock().unwrap();
        (state.picture, state.reply)
    };
    assert!(source == picture.cast() && info.is_null());
    // SAFETY: The worker, block and callback each hold one reference.
    assert_eq!(unsafe { (*picture).refs.load(SeqCst) }, 3);
    assert_eq!(flags, if reply.hidden { 3 } else { 1 });
    if reply.background {
        // SAFETY: Decode cannot return before the delivery thread joins.
        thread::spawn(|| unsafe { complete() }).join().unwrap();
    } else if reply.deliver_on_wait != 0 {
        SCRIPT.lock().unwrap().pending = true;
    } else if reply.decode == 0 || reply.callback != 0 {
        if reply.hold_block {
            retain(&BLOCK);
        }
        // SAFETY: The callback may run inline even for a failed decode.
        unsafe { complete() };
    }
    reply.decode
}

/// # Safety
/// The caller must keep the session alive until all pending callbacks drain.
// SAFETY: Unique VTDecompressionSession.h export in this executable.
#[unsafe(no_mangle)]
pub(super) unsafe fn VTDecompressionSessionWaitForAsynchronousFrames(session: Object) -> i32 {
    assert_eq!(session, address(&SESSION));
    let mut state = SCRIPT.lock().unwrap();
    state.waits += 1;
    if state.pending && state.waits == state.reply.deliver_on_wait {
        state.pending = false;
        drop(state);
        // SAFETY: This is the only delivery of the outstanding callback.
        unsafe { complete() };
    }
    0
}

/// # Safety
/// Invalidation follows the last wait and precedes the final session release.
// SAFETY: Unique VTDecompressionSession.h export in this executable.
#[unsafe(no_mangle)]
pub(super) unsafe fn VTDecompressionSessionInvalidate(session: Object) {
    assert_eq!(session, address(&SESSION));
    let mut state = SCRIPT.lock().unwrap();
    assert!(state.waits != 0 && !state.pending);
    state.invalidations += 1;
    if state.reply.hold_block {
        drop(state);
        // SAFETY: The decode retained this block until invalidation.
        unsafe { CFRelease(address(&BLOCK)) };
    }
}
