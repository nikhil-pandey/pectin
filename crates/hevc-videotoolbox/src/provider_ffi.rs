//! WebKit's VTVideoDecoderSPI and the decoder session. CoreMedia provides
//! the storage, the session caller owns the engine and format, and only the
//! worker uses the pool after start. Never borrow the whole provider during
//! a callback. An emission may synchronously invalidate the decoder.
#![allow(
    unsafe_code,
    reason = "dyld notification, CoreFoundation ownership and VideoToolbox SPI"
)]

use crate::engine_client::{ASYNCHRONOUS, Planes, Sand, Status};
use crate::framework::{framework, symbol};
use crate::hook;
use crate::provider::*;
use crate::sample_abi::Kept;
use crate::software::Time;
use crate::{engine, sand_ffi, software_session};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::{self, NonNull, null, null_mut};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

mod classes;

type Object = *const c_void;
type Context = *mut c_void;
#[cfg(not(test))]
type Factory = unsafe extern "C" fn(u32, Object, *mut Context) -> i32;
#[cfg(test)]
type Factory = unsafe fn(u32, Object, *mut Context) -> i32;
#[cfg(not(test))]
type Register = unsafe extern "C" fn(u32, Object, Factory) -> i32;
#[cfg(test)]
type Register = unsafe fn(u32, Object, Factory) -> i32;

#[cfg(test)]
#[path = "provider_test/framework.rs"]
pub(crate) mod mock;
#[cfg(test)]
use mock::{
    _dyld_register_func_for_add_image, CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex,
    CFDataGetBytePtr, CFDataGetLength, CFDataGetTypeID, CFDictionaryContainsKey,
    CFDictionaryCreate, CFDictionaryGetTypeID, CFDictionaryGetValue, CFEqual, CFGetTypeID,
    CFNumberCreate, CFRelease, CFRetain, dladdr, getprogname, kCFBooleanFalse, kCFBooleanTrue,
    kCFTypeDictionaryKeyCallBacks, kCFTypeDictionaryValueCallBacks, mhp_hvcc, mhp_info_keys,
    mhp_lhvc, mhp_log, mhp_names, os_log_create,
};
#[cfg(test)]
#[path = "provider_test/workload.rs"]
mod workload;
#[cfg(test)]
pub(crate) use workload::exercise_provider;

#[repr(C)]
pub(crate) struct Provider {
    session: Context,
    engine: Option<NonNull<engine::Engine>>,
    format: Object,
    software: bool,
    offered: Pixels,
}

// Match the storage requested by the CoreMedia class.
const _: () = {
    assert!(size_of::<Provider>() == 40 && align_of::<Provider>() == 8);
    assert!(offset_of!(Provider, session) == 0 && offset_of!(Provider, engine) == 8);
    assert!(offset_of!(Provider, format) == 16 && offset_of!(Provider, software) == 24);
    assert!(offset_of!(Provider, offered) == 28);
};

// Only dli_fname is read. libSystem fills four pointer-sized fields.
#[repr(C)]
struct Image {
    name: *const c_char,
    base: Object,
    symbol: *const c_char,
    address: Object,
}

const _: () = assert!(size_of::<Image>() == 32 && offset_of!(Image, name) == 0);

// SAFETY: These are the C allocator entry points on both production and test hosts.
unsafe extern "C" {
    fn malloc(size: usize) -> Context;
    fn free(data: Context);
}

// SAFETY: The Metal bundle links the system CoreFoundation and dyld entry points.
#[cfg(not(test))]
unsafe extern "C" {
    static mhp_hvcc: Object;
    static mhp_lhvc: Object;
    static mhp_info_keys: [Object; 3];
    static mhp_names: [Object; 5];
    fn dladdr(header: Object, image: *mut Image) -> i32;
    safe fn getprogname() -> *const c_char;
    fn os_log_create(subsystem: *const c_char, category: *const c_char) -> Context;
    fn mhp_log(log: Context, program: *const c_char, what: *const c_char, value: i32);
    fn _dyld_register_func_for_add_image(callback: unsafe extern "C" fn(Object, isize));
    fn CFGetTypeID(value: Object) -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryContainsKey(dict: Object, key: Object) -> u8;
    fn CFDictionaryGetValue(dict: Object, key: Object) -> Object;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(array: Object) -> isize;
    fn CFArrayGetValueAtIndex(array: Object, index: isize) -> Object;
    fn CFDataGetTypeID() -> usize;
    fn CFDataGetBytePtr(data: Object) -> *const u8;
    fn CFDataGetLength(data: Object) -> isize;
    fn CFNumberCreate(allocator: Object, kind: isize, value: *const i32) -> Object;
    fn CFDictionaryCreate(
        allocator: Object,
        keys: *const Object,
        values: *const Object,
        count: isize,
        key_callbacks: Object,
        value_callbacks: Object,
    ) -> Object;
    fn CFEqual(a: Object, b: Object) -> u8;
    fn CFRetain(value: Object) -> Object;
    fn CFRelease(value: Object);
    static kCFBooleanTrue: Object;
    static kCFBooleanFalse: Object;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
}

// VideoToolbox, CoreMedia and CoreVideo entry points used by the provider.
// The registration SPI takes the factory as an untyped pointer.
framework! {
    VTVideoDecoderGetClassID() -> Context;
    VTDecoderSessionGetPixelBufferPool(Context) -> Context;
    VTDecoderSessionSetPixelBufferAttributes(Context, Object) -> i32;
    VTDecoderSessionEmitDecodedFrame(Context, Context, i32, u32, Context) -> i32;
    CMDerivedObjectCreate(Object, Object, Context, *mut Context) -> i32;
    CMBaseObjectGetDerivedStorage(Context) -> *mut Provider;
    CMFormatDescriptionGetExtension(Object, Object) -> Object;
    CMFormatDescriptionGetMediaSubType(Object) -> u32;
    CMFormatDescriptionEqual(Object, Object) -> u8;
    CMSampleBufferGetDataBuffer(Object) -> Object;
    CMSampleBufferGetFormatDescription(Object) -> Object;
    CMSampleBufferGetNumSamples(Object) -> isize;
    CMSampleBufferGetPresentationTimeStamp(Object) -> Time;
    CMGetAttachment(Object, Object, *mut u32) -> Object;
    CMBlockBufferGetDataPointer(Object, usize, *mut usize, *mut usize, *mut *const u8) -> i32;
    CMBlockBufferGetDataLength(Object) -> usize;
    CMBlockBufferCopyDataBytes(Object, usize, usize, Context) -> i32;
    CVPixelBufferPoolCreatePixelBuffer(Object, Context, *mut Context) -> i32;
    CVPixelBufferPoolGetPixelBufferAttributes(Context) -> Object;
    CVPixelBufferLockBaseAddress(Context, u64) -> i32;
    CVPixelBufferUnlockBaseAddress(Context, u64) -> i32;
    CVPixelBufferGetBaseAddressOfPlane(Context, usize) -> *mut u8;
    CVPixelBufferGetBytesPerRowOfPlane(Context, usize) -> usize;
    CVPixelBufferGetPixelFormatType(Context) -> u32;
    CVPixelBufferGetWidth(Context) -> usize;
    CVPixelBufferGetHeight(Context) -> usize;
    CVBufferRemoveAllAttachments(Context);
    {
        format: *const Object = symbol(c"kCVPixelBufferPixelFormatTypeKey")?.cast();
        width: *const Object = symbol(c"kCVPixelBufferWidthKey")?.cast();
        height: *const Object = symbol(c"kCVPixelBufferHeightKey")?.cast();
        surface: *const Object = symbol(c"kCVPixelBufferIOSurfacePropertiesKey")?.cast();
        atoms: *const Object = symbol(c"kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms")?.cast();
        alpha: *const Object = symbol(c"kCMFormatDescriptionExtension_ContainsAlphaChannel")?.cast();
        reset: *const Object = symbol(c"kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding")?.cast();
        using: *const Object = symbol(c"kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder")?.cast();
        register: Register = {
            let address = symbol(c"VTRegisterVideoDecoderWithInfo")?;
            #[cfg(test)]
            {
                assert_eq!(address, mock::VTRegisterVideoDecoderWithInfo as Context);
                mock::VTRegisterVideoDecoderWithInfo
            }
            #[cfg(not(test))]
            // SAFETY: The registration SPI takes a codec, a dictionary and a C ABI factory.
            unsafe { core::mem::transmute::<Context, Register>(address) }
        };
    }
}

static mut API: MaybeUninit<Api> = MaybeUninit::uninit();
static READY: AtomicBool = AtomicBool::new(false);

fn resolve() -> bool {
    static INITIALIZING: AtomicBool = AtomicBool::new(false);
    if READY.load(Ordering::Acquire) {
        return true;
    }
    let Some(api) = Api::load() else { return false };
    #[cfg(test)]
    mock::check_keys(&api);
    if !software_session::resolve() || INITIALIZING.swap(true, Ordering::AcqRel) {
        return READY.load(Ordering::Acquire);
    }
    // SAFETY: Exactly one writer, no readers before publication. Resolution
    // failures above leave the table retryable on the next matching image.
    unsafe { (&raw mut API).write(MaybeUninit::new(api)) };
    READY.store(true, Ordering::Release);
    true
}

/// # Safety
/// Call only after resolve succeeds, including via a registered callback.
unsafe fn vt() -> &'static Api {
    // SAFETY: Registration follows publication and the table never changes.
    unsafe { &*(&raw const API).cast::<Api>() }
}

// The process filter enables logging before dyld publishes any callback.
static LOGGING: AtomicBool = AtomicBool::new(false);
static LOG: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub(crate) fn note(what: &CStr, value: i32) {
    if !LOGGING.load(Ordering::Acquire) {
        return;
    }
    let mut log = LOG.load(Ordering::Acquire);
    if log.is_null() {
        // SAFETY: Both literals and the returned logger live for the process.
        log =
            unsafe { os_log_create(c"io.github.cosmo.pectin.hevc".as_ptr(), c"decoder".as_ptr()) };
        LOG.store(log, Ordering::Release);
    }
    // SAFETY: The logger consumes the process name and message synchronously.
    unsafe { mhp_log(log, getprogname(), what.as_ptr(), value) };
}

// A +1 CF reference. Keep the inner pointer private to this module.
struct Owned(Object);

impl Owned {
    fn into_raw(self) -> Context {
        let raw = self.0.cast_mut();
        core::mem::forget(self);
        raw
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: Every instance owns a single Create or Retain result.
        unsafe { CFRelease(self.0) };
    }
}

/// # Safety
/// Lend count live, non-null CF keys and values, or null arrays for zero.
unsafe fn dictionary(keys: *const Object, values: *const Object, count: isize) -> Option<Owned> {
    // SAFETY: The type callbacks retain the objects and copy both arrays.
    unsafe {
        let object = CFDictionaryCreate(
            null(),
            keys,
            values,
            count,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        (!object.is_null()).then(|| Owned(object))
    }
}

fn number(value: u32) -> Option<Owned> {
    // SAFETY: kCFNumberIntType is 9. CF copies this initialized C int.
    let object = unsafe { CFNumberCreate(null(), 9, &(value as i32)) };
    (!object.is_null()).then(|| Owned(object))
}

/// # Safety
/// Requires the published API and a live format description for this call.
unsafe fn copy_hvcc(format: Object) -> Option<Owned> {
    // SAFETY: Each borrowed extension stays live through format. Check CF
    // types before dictionary, array and data operations, then retain the data.
    unsafe {
        let vt = vt();
        let atoms = (vt.CMFormatDescriptionGetExtension)(format, *vt.atoms);
        if atoms.is_null()
            || CFGetTypeID(atoms) != CFDictionaryGetTypeID()
            || CFDictionaryContainsKey(atoms, mhp_lhvc) != 0
            || (vt.CMFormatDescriptionGetExtension)(format, *vt.alpha) == kCFBooleanTrue
        {
            return None;
        }
        let mut value = CFDictionaryGetValue(atoms, mhp_hvcc);
        if !value.is_null()
            && CFGetTypeID(value) == CFArrayGetTypeID()
            && CFArrayGetCount(value) == 1
        {
            value = CFArrayGetValueAtIndex(value, 0);
        }
        if value.is_null() || CFGetTypeID(value) != CFDataGetTypeID() {
            return None;
        }
        Some(Owned(CFRetain(value)))
    }
}

/// # Safety
/// The owner must retain a CFData returned by copy_hvcc. CoreMedia keeps the
/// format's extension data immutable for this borrow.
unsafe fn hvcc(header: &Owned) -> Option<&[u8]> {
    // SAFETY: Both properties belong to the retained data object. An empty
    // CFData may have no backing allocation.
    unsafe {
        let data = CFDataGetBytePtr(header.0);
        let size = usize::try_from(CFDataGetLength(header.0)).ok()?;
        if size == 0 {
            Some(&[])
        } else if data.is_null() {
            None
        } else {
            Some(core::slice::from_raw_parts(data, size))
        }
    }
}

/// # Safety
/// The API must have been resolved by the dyld callback.
unsafe fn wish(pixels: Pixels) -> Option<Owned> {
    // SAFETY: All keys reference the published globals. The nonzero components
    // plus the empty surface dictionary fit the four slots and remain live
    // until CFDictionaryCreate takes its references.
    unsafe {
        let vt = vt();
        let surface = dictionary(null(), null(), 0)?;
        let mut keys = [*vt.surface; 4];
        let mut values = [surface.0; 4];
        let mut numbers = [None, None, None];
        let mut count = 1;
        let fields = [
            (*vt.format, pixels.format),
            (*vt.width, pixels.width),
            (*vt.height, pixels.height),
        ];
        for (slot, (key, value)) in numbers.iter_mut().zip(fields) {
            if value != 0 {
                keys[count] = key;
                values[count] = slot.insert(number(value)?).0;
                count += 1;
            }
        }
        dictionary(keys.as_ptr(), values.as_ptr(), count as isize)
    }
}

/// # Safety
/// The session caller during start, then the worker, owns the offered fields.
unsafe fn offer(p: *mut Provider, pixels: Pixels) -> i32 {
    // SAFETY: The client owns the live session through this synchronous call.
    unsafe {
        if (*p).offered == pixels {
            return 0;
        }
        let Some(attributes) = wish(pixels) else {
            return ALLOCATION_FAILED;
        };
        let result = (vt().VTDecoderSessionSetPixelBufferAttributes)((*p).session, attributes.0);
        if result == 0 {
            (*p).offered = pixels;
        }
        result
    }
}

/// # Safety
/// The worker supplies the active provider for the duration of this request.
unsafe fn fresh(p: *mut Provider, pixels: Pixels) -> Option<Owned> {
    // SAFETY: The pool belongs to the session. A successful allocation owns
    // a new buffer. Reject mismatches before any access to its plane storage.
    unsafe {
        if offer(p, pixels) != 0 {
            return None;
        }
        let vt = vt();
        let pool = (vt.VTDecoderSessionGetPixelBufferPool)((*p).session);
        let mut buffer = null_mut();
        if pool.is_null()
            || (vt.CVPixelBufferPoolCreatePixelBuffer)(null(), pool, &mut buffer) != 0
            || buffer.is_null()
        {
            return None;
        }
        let owned = Owned(buffer);
        ((vt.CVPixelBufferGetPixelFormatType)(buffer) == pixels.format
            && (vt.CVPixelBufferGetWidth)(buffer) == pixels.width as usize
            && (vt.CVPixelBufferGetHeight)(buffer) == pixels.height as usize)
            .then_some(owned)
    }
}

/// # Safety
/// The worker lends a live provider and a synchronized, unmapped-for-write
/// frame until this call returns. Transfer the resulting image to emit.
pub(crate) unsafe fn take(p: *mut Provider, picture: &Sand, full_range: u32) -> Context {
    let pixels = Pixels::new(picture.depth, full_range, picture.width, picture.height);
    // SAFETY: The freshly allocated buffer has the requested dimensions and
    // two planes. The lock grants exclusive access through conversion, and
    // the SAND converter validates both row strides before writing.
    unsafe {
        let Some(image) = fresh(p, pixels) else {
            return null_mut();
        };
        let vt = vt();
        let b = image.0.cast_mut();
        if (vt.CVPixelBufferLockBaseAddress)(b, 0) != 0 {
            return null_mut();
        }
        let out = Planes {
            plane: [
                (vt.CVPixelBufferGetBaseAddressOfPlane)(b, 0).cast(),
                (vt.CVPixelBufferGetBaseAddressOfPlane)(b, 1).cast(),
            ],
            stride: [
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(b, 0),
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(b, 1),
            ],
        };
        let good = sand_ffi::convert(picture, &out, 0, picture.height);
        (vt.CVPixelBufferUnlockBaseAddress)(b, 0);
        if good { image.into_raw() } else { null_mut() }
    }
}

/// # Safety
/// Lend a live retained sample or the constructor's probe header.
unsafe fn crop(k: *const Kept) -> Crop {
    // SAFETY: Only immutable geometry is read, never software callback fields.
    unsafe {
        Crop {
            pixels: Pixels::new((*k).depth, (*k).full_range, (*k).width, (*k).height),
            left: (*k).left,
            top: (*k).top,
            depth: (*k).depth,
        }
    }
}

/// # Safety
/// The engine supplies its live context and a retained first sample. The
/// returned software session belongs to the worker through software_close.
pub(crate) unsafe fn software_open(
    p: *mut Provider,
    first: *const Kept,
) -> *mut software_session::Session {
    // SAFETY: The software decoder borrows the header and attributes during creation.
    // Use the client pool directly when no extra cropping is required.
    unsafe {
        let crop = crop(first);
        if crop.depth == 0 || crop.needed() {
            let mut whole = Pixels::default();
            if crop.depth != 0 {
                whole.format = crop.pixels.format;
            }
            let Some(attributes) = wish(whole) else {
                return null_mut();
            };
            return software_session::open(first, attributes.0);
        }
        if offer(p, crop.pixels) != 0 {
            return null_mut();
        }
        let vt = vt();
        let pool = (vt.VTDecoderSessionGetPixelBufferPool)((*p).session);
        if pool.is_null() {
            return null_mut();
        }
        software_session::open(first, (vt.CVPixelBufferPoolGetPixelBufferAttributes)(pool))
    }
}

/// # Safety
/// Both buffers must have the verified format and visible bounds, be locked
/// and disjoint, with the destination exclusively writable by this worker.
unsafe fn copy_planes(source: Context, dest: Context, crop: &Crop) -> bool {
    // SAFETY: The retained buffers remain locked throughout both plane copies.
    let vt = unsafe { vt() };
    for plane in 0..2 {
        // SAFETY: The accepted bi-planar format provides both indexed planes.
        let (input, output, from, to) = unsafe {
            (
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(source, plane),
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(dest, plane),
                (vt.CVPixelBufferGetBaseAddressOfPlane)(source, plane),
                (vt.CVPixelBufferGetBaseAddressOfPlane)(dest, plane),
            )
        };
        let Some(rows) = crop.rows(plane, input, output) else {
            return false;
        };
        if from.is_null() || to.is_null() {
            return false;
        }
        for row in 0..rows.count {
            // SAFETY: fits checked dimensions, rows checked each stride and
            // offset. Copy only visible bytes, leaving row padding untouched.
            unsafe {
                ptr::copy_nonoverlapping(
                    from.add(rows.offset + row * input),
                    to.add(row * output),
                    rows.width,
                );
            }
        }
    }
    true
}

/// # Safety
/// The worker owns the provider and lends its retained software image. The
/// source format has been checked against crop.fits.
unsafe fn cut(p: *mut Provider, source: Context, crop: &Crop) -> Option<Owned> {
    const READ_ONLY: u64 = 1;
    // SAFETY: Allocate a distinct destination, acquire both locks before
    // reading addresses, and release each successful lock exactly once.
    unsafe {
        let image = fresh(p, crop.pixels)?;
        let dest = image.0.cast_mut();
        let vt = vt();
        if (vt.CVPixelBufferLockBaseAddress)(source, READ_ONLY) != 0 {
            return None;
        }
        let mut copied = false;
        if (vt.CVPixelBufferLockBaseAddress)(dest, 0) == 0 {
            copied = copy_planes(source, dest, crop);
            (vt.CVPixelBufferUnlockBaseAddress)(dest, 0);
        }
        (vt.CVPixelBufferUnlockBaseAddress)(source, READ_ONLY);
        copied.then_some(image)
    }
}

/// # Safety
/// The sole worker lends its session and a sample submitted to that session.
/// Transfer any returned image to emit exactly once.
pub(crate) unsafe fn software_take(
    p: *mut Provider,
    session: *mut software_session::Session,
    sample: *mut Kept,
    status: &mut Status,
) -> Context {
    // SAFETY: The worker supplies the session from software_open and its
    // retained sample. Completion transfers any retained buffer to us.
    let (b, result) = unsafe { software_session::take(session, sample) };
    *status = software_status(result);
    if b.is_null() {
        return null_mut();
    }
    let image = Owned(b);
    // SAFETY: The image stays alive through format queries and any copy.
    // The engine retains the sample through this callback.
    unsafe {
        let crop = crop(sample);
        let vt = vt();
        let actual = Pixels {
            format: (vt.CVPixelBufferGetPixelFormatType)(b),
            width: (vt.CVPixelBufferGetWidth)(b) as u32,
            height: (vt.CVPixelBufferGetHeight)(b) as u32,
        };
        if crop.needed() {
            if crop.fits(actual)
                && let Some(result) = cut(p, b, &crop)
            {
                return result.into_raw();
            }
        } else if offer(p, actual) == 0 {
            // The outer session adds the file's attachments.
            (vt.CVBufferRemoveAllAttachments)(b);
            return image.into_raw();
        }
    }
    *status = Status::Damaged;
    null_mut()
}

/// # Safety
/// The worker passes one accepted token, its owned image or null, and the
/// live session context. The session may synchronously invalidate itself.
pub(crate) unsafe fn emit(
    p: *mut Provider,
    token: Context,
    status: Status,
    taken: Context,
    asynchronous: bool,
) {
    // SAFETY: Read the session before emitting. Do not access the provider
    // afterward. The image is borrowed by VideoToolbox only through the call.
    unsafe {
        let session = (*p).session;
        (vt().VTDecoderSessionEmitDecodedFrame)(
            session,
            token,
            status_of(status),
            output_flags(status, asynchronous),
            taken,
        );
        if !taken.is_null() {
            CFRelease(taken);
        }
    }
}

// VideoToolbox calls these private ABI entries by address. Rust callers
// and the hosted workload use the bodies directly.
macro_rules! class_slot {
    ($symbol:ident => $body:ident($($arg:ident: $ty:ty),*) $(-> $result:ty)?) => {
        unsafe extern "C" fn $symbol($($arg: $ty),*) $(-> $result)? {
            // SAFETY: The SPI caller supplies the arguments required by the body.
            unsafe { $body($($arg),*) }
        }
    };
}

class_slot!(mhp_start_session => start_session(object: Context, session: Context, format: Object) -> i32);
class_slot!(mhp_invalidate => invalidate(object: Context) -> i32);
class_slot!(mhp_finalize => finalize(object: Context));
class_slot!(mhp_decode => decode(object: Context, frame: Context, sample: Object, flags: u32, info: *mut u32) -> i32);
class_slot!(mhp_finish => finish(object: Context) -> i32);
class_slot!(mhp_accepts => accepts(object: Context, format: Object) -> u8);
class_slot!(mhp_copy_property => copy_property(object: Context, key: Object, allocator: Object, out: *mut Object) -> i32);
class_slot!(mhp_copy_supported => copy_supported(object: Context, out: *mut Object) -> i32);

/// # Safety
/// The SPI passes a live initialized decoder, a session that remains valid
/// through invalidate, and a borrowed format. Start is serialized per object.
unsafe fn start_session(object: Context, session: Context, format: Object) -> i32 {
    // SAFETY: CoreMedia owns the decoder and its derived storage.
    let vt = unsafe { vt() };
    // SAFETY: Start is the sole writer of the session and format.
    let p = unsafe { (vt.CMBaseObjectGetDerivedStorage)(object) };
    // SAFETY: The factory initialized the non-null storage before returning it.
    if p.is_null() || unsafe { (*p).engine }.is_some() || session.is_null() || format.is_null() {
        return PARAMETER;
    }
    // SAFETY: VideoToolbox lends this format through start.
    let codec = unsafe { (vt.CMFormatDescriptionGetMediaSubType)(format) };
    if !matches!(codec, HVC1 | HEV1) {
        return UNSUPPORTED;
    }
    // SAFETY: Keep the configuration bytes alive through probe and creation.
    let Some(header) = (unsafe { copy_hvcc(format) }) else {
        return UNSUPPORTED;
    };
    // SAFETY: Start owns the engine slot. The new engine borrows the provider
    // and can synchronously request software attributes during creation.
    // Publish the owner only when creation has returned.
    let (software, info) = unsafe {
        (*p).session = session;
        let data = hvcc(&header);
        let info = data.and_then(engine::probe);
        let software = (*p).software;
        if (software || info.is_some())
            && let Some(data) = data
        {
            (*p).engine = engine::create(data, p, software);
        }
        (software, info)
    };
    drop(header);
    // SAFETY: On success the provider owns one retained format, otherwise
    // destroy any created engine before returning the failure to the caller.
    unsafe {
        let result = if (*p).engine.is_none() {
            UNSUPPORTED
        } else if let Some(info) = info {
            offer(
                p,
                Pixels::new(info.depth, info.full_range, info.width, info.height),
            )
        } else {
            0
        };
        if result == 0 {
            (*p).format = CFRetain(format);
        } else if let Some(engine) = (*p).engine {
            engine::destroy(engine);
            (*p).engine = None;
        }
        note(
            if software {
                c"start in software"
            } else {
                c"start"
            },
            result,
        );
        result
    }
}

/// # Safety
/// CoreMedia serializes teardown and keeps the object's derived storage live.
unsafe fn teardown(object: Context) {
    // SAFETY: Detach the engine before draining callbacks. Destruction also
    // handles calls from emit itself. Release the retained format only once.
    unsafe {
        let p = (vt().CMBaseObjectGetDerivedStorage)(object);
        if let Some(engine) = (*p).engine.take() {
            engine::destroy(engine);
        }
        if !(*p).format.is_null() {
            CFRelease((*p).format);
        }
        (*p).format = null();
    }
}

/// # Safety
/// CoreMedia serializes teardown and keeps the object's derived storage live.
unsafe fn invalidate(object: Context) -> i32 {
    // SAFETY: The current decoder owns this storage throughout invalidation.
    unsafe { teardown(object) };
    0
}

/// # Safety
/// CoreMedia supplies the final live reference before freeing the storage.
unsafe fn finalize(object: Context) {
    // SAFETY: Finalization also works after an earlier invalidate.
    unsafe { teardown(object) };
}

/// # Safety
/// Lend a live provider with an engine and a non-null new format description.
/// The caller serializes updates to this object's format.
unsafe fn change_format(p: *mut Provider, format: Object) -> Result<(), i32> {
    // SAFETY: The immutable hvcC bytes live through the parameter update.
    // Retain the new format before releasing the old one on success.
    unsafe {
        let header = copy_hvcc(format).ok_or(UNSUPPORTED)?;
        let engine = (*p).engine.ok_or(INVALID_SESSION)?;
        let status =
            hvcc(&header).map_or(Status::Unsupported, |data| engine::parameters(engine, data));
        drop(header);
        if status != Status::Ok {
            return Err(status_of(status));
        }
        CFRetain(format);
        CFRelease((*p).format);
        (*p).format = format;
    }
    Ok(())
}

/// # Safety
/// The SPI lends a decoder, sample and optional writable info flags. The
/// token stays valid through emit if accepted. One caller submits at a time.
unsafe fn decode(
    object: Context,
    frame: Context,
    sample: Object,
    flags: u32,
    info: *mut u32,
) -> i32 {
    // SAFETY: The object remains live throughout the call. Its format
    // belongs to the session and sample owns the borrowed block and format.
    let (vt, engine, block) = unsafe {
        let vt = vt();
        let p = (vt.CMBaseObjectGetDerivedStorage)(object);
        if (*p).engine.is_none() {
            return INVALID_SESSION;
        }
        let format = (vt.CMSampleBufferGetFormatDescription)(sample);
        let block = (vt.CMSampleBufferGetDataBuffer)(sample);
        if block.is_null() || (vt.CMSampleBufferGetNumSamples)(sample) != 1 {
            return BAD_DATA;
        }
        if !format.is_null()
            && format != (*p).format
            && (vt.CMFormatDescriptionEqual)(format, (*p).format) == 0
            && let Err(status) = change_format(p, format)
        {
            return status;
        }
        // Read the current owner after the parameter update has returned.
        let Some(engine) = (*p).engine else {
            return INVALID_SESSION;
        };
        (vt, engine, block)
    };
    // SAFETY: The block owns its immutable bytes. Borrow the direct pointer
    // only when it covers all of them. Otherwise copy into an owned allocation.
    let mut copy = null_mut();
    let mut data = null();
    let mut contiguous = 0;
    // SAFETY: size is checked before allocating or passing it to CoreMedia.
    let size = unsafe { (vt.CMBlockBufferGetDataLength)(block) };
    if !(1..=64 << 20).contains(&size) {
        return BAD_DATA;
    }
    // SAFETY: The pointer and length slots are writable, disjoint and local.
    unsafe {
        if (vt.CMBlockBufferGetDataPointer)(block, 0, &mut contiguous, null_mut(), &mut data) != 0
            || contiguous < size
        {
            copy = malloc(size);
            if copy.is_null() || (vt.CMBlockBufferCopyDataBytes)(block, 0, size, copy) != 0 {
                free(copy);
                return BAD_DATA;
            }
            data = copy.cast();
        }
    }
    // SAFETY: The caller owns info and the engine borrows the bytes only
    // through decode. Avoid accessing the provider after a nested emit.
    let status = unsafe {
        let reset = (vt.CMGetAttachment)(sample, *vt.reset, null_mut()) == kCFBooleanTrue;
        let engine_flags = decode_flags(flags, reset);
        if !info.is_null() && engine_flags & ASYNCHRONOUS != 0 {
            *info |= ASYNC_INFO;
        }
        let time = (vt.CMSampleBufferGetPresentationTimeStamp)(sample);
        // A missing pointer is a damaged sample. Keep the engine's normal
        // token and emission handling even in that case.
        let bytes = (!data.is_null()).then(|| core::slice::from_raw_parts(data, size));
        let status = engine::decode(engine, bytes, frame, shown(time), engine_flags);
        free(copy);
        status
    };
    if status == Status::Ok {
        0
    } else {
        INVALID_SESSION
    }
}

/// # Safety
/// VideoToolbox supplies a live decoder and serializes invalidation.
unsafe fn finish(object: Context) -> i32 {
    // SAFETY: The active engine drains all jobs before returning.
    unsafe {
        if let Some(engine) = (*(vt().CMBaseObjectGetDerivedStorage)(object)).engine {
            engine::finish(engine);
        }
    }
    0
}

/// # Safety
/// The active decoder and optional incoming format are borrowed for this call.
unsafe fn accepts(object: Context, format: Object) -> u8 {
    // SAFETY: The active engine retains the old format. Both configuration
    // objects stay retained through their probes. Compare all four fields.
    unsafe {
        let vt = vt();
        let p = (vt.CMBaseObjectGetDerivedStorage)(object);
        if (*p).engine.is_none()
            || format.is_null()
            || (vt.CMFormatDescriptionGetMediaSubType)(format)
                != (vt.CMFormatDescriptionGetMediaSubType)((*p).format)
        {
            return 0;
        }
        let (Some(new), Some(old)) = (copy_hvcc(format), copy_hvcc((*p).format)) else {
            return 0;
        };
        let Some(info) = hvcc(&new).and_then(engine::probe) else {
            return 0;
        };
        u8::from(hvcc(&old).and_then(engine::probe) == Some(info))
    }
}

/// # Safety
/// Supply a live decoder, valid key and writable CFTypeRef result on success.
unsafe fn copy_property(object: Context, key: Object, _: Object, out: *mut Object) -> i32 {
    // SAFETY: The object owns its engine during this query. Transfer a +1
    // reference to the caller for the one supported property.
    unsafe {
        let vt = vt();
        if CFEqual(key, *vt.using) == 0 {
            return PROPERTY_NOT_SUPPORTED;
        }
        let engine = (*(vt.CMBaseObjectGetDerivedStorage)(object)).engine;
        let software = engine.is_some_and(|engine| engine::in_software(engine));
        out.write(CFRetain(if software {
            kCFBooleanFalse
        } else {
            kCFBooleanTrue
        }));
    }
    0
}

/// # Safety
/// The caller supplies a writable CFDictionaryRef result and takes ownership.
unsafe fn copy_supported(_: Context, out: *mut Object) -> i32 {
    // SAFETY: The dictionary copies the key and retains the empty attributes.
    unsafe {
        let Some(none) = dictionary(null(), null(), 0) else {
            return ALLOCATION_FAILED;
        };
        let Some(supported) = dictionary(vt().using, &none.0, 1) else {
            return ALLOCATION_FAILED;
        };
        out.write(supported.into_raw());
    }
    0
}

/// # Safety
/// The registered factory receives an optional allocator and a nullable,
/// otherwise writable output slot. CoreMedia owns the returned storage.
unsafe fn make(codec: u32, allocator: Object, out: *mut Context, software: bool) -> i32 {
    if out.is_null() {
        return PARAMETER;
    }
    // SAFETY: The output is exclusive through creation. Refuse recursive
    // entry from Apple's software decoder as well as absent hardware.
    unsafe {
        out.write(null_mut());
        if !supports(codec, software)
            || software_session::making()
            || (!software && !engine::available())
        {
            if !software {
                note(c"factory refused", codec as i32);
            }
            return UNSUPPORTED;
        }
    }
    // SAFETY: The class table starts with CMBaseVTable and reserves exactly the
    // checked Provider size. CoreMedia returns aligned, exclusive storage.
    unsafe {
        let vt = vt();
        let mut object = null_mut();
        let result = (vt.CMDerivedObjectCreate)(
            allocator,
            (&raw const classes::TABLE).cast(),
            (vt.VTVideoDecoderGetClassID)(),
            &mut object,
        );
        if result != 0 {
            return result;
        }
        if object.is_null() {
            return ALLOCATION_FAILED;
        }
        let p = (vt.CMBaseObjectGetDerivedStorage)(object);
        p.write(Provider {
            session: null_mut(),
            engine: None,
            format: null(),
            software,
            offered: Pixels::default(),
        });
        out.write(object);
    }
    0
}

#[cfg(test)]
use {make_hardware as factory, make_software as software_factory, on_image as image_added};

#[cfg(not(test))]
unsafe extern "C" fn factory(codec: u32, allocator: Object, out: *mut Context) -> i32 {
    // SAFETY: The registered factory receives the allocator and output described by make.
    unsafe { make_hardware(codec, allocator, out) }
}

#[cfg(not(test))]
unsafe extern "C" fn software_factory(codec: u32, allocator: Object, out: *mut Context) -> i32 {
    // SAFETY: The registered factory receives the allocator and output described by make.
    unsafe { make_software(codec, allocator, out) }
}

/// # Safety
/// Use the factory contract documented by make.
unsafe fn make_hardware(codec: u32, allocator: Object, out: *mut Context) -> i32 {
    // SAFETY: Forward the system allocator and output unchanged.
    unsafe { make(codec, allocator, out, false) }
}

/// # Safety
/// Use the factory contract documented by make.
unsafe fn make_software(codec: u32, allocator: Object, out: *mut Context) -> i32 {
    // SAFETY: Forward the system allocator and output unchanged.
    unsafe { make(codec, allocator, out, true) }
}

/// # Safety
/// The two decoder APIs must be published. Name is a static CFString.
unsafe fn enter(codec: u32, name: Object, hardware: bool) {
    let Some(rating) = number(if hardware { 1000 } else { 100 }) else {
        return;
    };
    // SAFETY: All three keys and corresponding objects are live through
    // registration. Both factories live for the lifetime of the bundle.
    unsafe {
        let values = [
            name,
            if hardware {
                kCFBooleanTrue
            } else {
                kCFBooleanFalse
            },
            rating.0,
        ];
        let Some(info) = dictionary(mhp_info_keys.as_ptr(), values.as_ptr(), 3) else {
            return;
        };
        let make_one = if hardware { factory } else { software_factory };
        let result = (vt().register)(codec, info.0, make_one);
        note(
            if hardware {
                c"registered"
            } else {
                c"registered without hardware"
            },
            result,
        );
    }
}

fn enroll() {
    static HARDWARE: AtomicBool = AtomicBool::new(false);
    static SOFTWARE: AtomicBool = AtomicBool::new(false);
    if !resolve() {
        return;
    }
    // SAFETY: Successful resolution publishes all framework declarations.
    // The exchanges prevent duplicates if dyld delivers another matching image.
    unsafe {
        if !HARDWARE.load(Ordering::SeqCst)
            && engine::available()
            && !HARDWARE.swap(true, Ordering::SeqCst)
        {
            enter(HVC1, mhp_names[0], true);
            enter(HEV1, mhp_names[1], true);
            enter(DVHE, mhp_names[2], true);
        }
        if !SOFTWARE.swap(true, Ordering::SeqCst) {
            enter(HEV1, mhp_names[3], false);
            enter(DVHE, mhp_names[4], false);
        }
    }
}

/// # Safety
/// dyld supplies a live Mach header and keeps the image loaded for the call.
#[cfg(not(test))]
unsafe extern "C" fn image_added(header: Object, slide: isize) {
    // SAFETY: Forward the header and slide during the dyld notification.
    unsafe { on_image(header, slide) }
}

/// # Safety
/// The header must remain valid throughout the image notification.
unsafe fn on_image(header: Object, _: isize) {
    let mut image = MaybeUninit::<Image>::uninit();
    // SAFETY: dyld lends the header for the duration of this callback.
    if unsafe { dladdr(header, image.as_mut_ptr()) } == 0 {
        return;
    }
    // SAFETY: Successful lookup initializes the path field, which may be null.
    let path = unsafe { (&raw const (*image.as_ptr()).name).read() };
    // SAFETY: The image name remains live through this callback.
    if !path.is_null() && hook::is_videotoolbox(unsafe { CStr::from_ptr(path) }) {
        enroll();
    }
}

// SAFETY: The native constructor references this entry once at load time.
// That reference also pulls the provider out of the Metal static archive.
#[cfg(not(test))]
#[unsafe(no_mangle)]
extern "C" fn mhp_start() {
    install();
}

// Run the same installation logic before the host workload begins.
#[cfg(test)]
#[used]
// SAFETY: Both loader sections contain pointers to no-argument C functions.
#[cfg_attr(
    target_vendor = "apple",
    unsafe(link_section = "__DATA,__mod_init_func")
)]
#[cfg_attr(not(target_vendor = "apple"), unsafe(link_section = ".init_array"))]
static INSTALL: extern "C" fn() = {
    extern "C" fn initialize() {
        install();
    }
    initialize
};

fn install() {
    let program = getprogname();
    // SAFETY: A non-null getprogname result is terminated and borrowed here.
    let name = (!program.is_null()).then(|| unsafe { CStr::from_ptr(program) });
    if hook::install_in(name) {
        LOGGING.store(true, Ordering::Release);
        // SAFETY: dyld takes a process-lifetime callback, including for images already loaded.
        unsafe { _dyld_register_func_for_add_image(image_added) };
    }
}
