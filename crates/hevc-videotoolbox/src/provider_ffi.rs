//! WebKit's VTVideoDecoderSPI and the engine.h callbacks. CoreMedia provides
//! the storage, the session caller owns the engine and format, and only the
//! worker uses the pool after start. Never borrow the whole provider during
//! a callback. An emission may synchronously invalidate the decoder.
#![allow(
    unsafe_code,
    reason = "dyld notification, CoreFoundation ownership and VideoToolbox SPI"
)]

use crate::engine_client::{ASYNCHRONOUS, Client, Info, Sand, Status};
use crate::framework::{framework, symbol};
use crate::hook;
use crate::provider::*;
use crate::sample_abi::Kept;
use crate::software::Time;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::{self, null, null_mut};
use core::sync::atomic::{AtomicBool, Ordering};

type Object = *const c_void;
type Context = *mut c_void;
type Note = unsafe extern "C" fn(*const c_char, i32);
type Factory = unsafe extern "C" fn(u32, Object, *mut Context) -> i32;

#[repr(C)]
struct Provider {
    session: Context,
    engine: Context,
    format: Object,
    software: bool,
    offered: Pixels,
}

#[repr(C)]
struct Planes {
    plane: [*mut u8; 2],
    stride: [usize; 2],
}

// Match provider_spi.c and the native sand.h checks in video_layout.c.
const _: () = {
    assert!(size_of::<Provider>() == 40 && align_of::<Provider>() == 8);
    assert!(offset_of!(Provider, session) == 0 && offset_of!(Provider, engine) == 8);
    assert!(offset_of!(Provider, format) == 16 && offset_of!(Provider, software) == 24);
    assert!(offset_of!(Provider, offered) == 28);
    assert!(size_of::<Planes>() == 32 && offset_of!(Planes, stride) == 16);
};

// SAFETY: provider_spi.c supplies immutable literals, a VTVideoDecoderVTable
// whose first member is CMBaseVTable, and dyld's borrowed image path.
// CoreFoundation and libSystem are already linked into the Metal bundle.
unsafe extern "C" {
    static mhp_table: u8;
    static mhp_hvcc: Object;
    static mhp_lhvc: Object;
    static mhp_info_keys: [Object; 3];
    static mhp_names: [Object; 5];
    fn mhp_image_name(header: Object) -> *const c_char;
    fn _dyld_register_func_for_add_image(callback: unsafe extern "C" fn(Object, isize));
    fn malloc(size: usize) -> Context;
    fn free(data: Context);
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

// SAFETY: engine.h copies Client on creation. The callbacks lend Kept and
// Sand records for the call. software.h and sand.h own their opaque handles.
unsafe extern "C" {
    fn mhe_probe(data: *const u8, size: usize, info: *mut Info) -> Status;
    fn mhe_create(data: *const u8, size: usize, client: &Client, out: *mut Context) -> Status;
    fn mhe_create_software(
        data: *const u8,
        size: usize,
        client: &Client,
        out: *mut Context,
    ) -> Status;
    fn mhe_parameters(engine: Context, data: *const u8, size: usize) -> Status;
    fn mhe_decode(
        engine: Context,
        data: *const u8,
        size: usize,
        token: Context,
        shown: i64,
        flags: u32,
    ) -> Status;
    fn mhe_available() -> bool;
    fn mhe_in_software(engine: Context) -> bool;
    fn mhe_finish(engine: Context);
    fn mhe_destroy(engine: Context);
    fn mhs_resolve() -> bool;
    fn mhs_making() -> bool;
    fn mhs_open(first: Object, attributes: Object) -> Context;
    fn mhs_give(session: Context, sample: Context, hidden: bool, reset: bool);
    fn mhs_take(session: Context, sample: Context, status: *mut i32) -> Context;
    fn mhs_close(session: Context);
    fn sand_convert(picture: &Sand, out: &Planes, from: u32, to: u32) -> bool;
}

// VideoToolbox, CoreMedia and CoreVideo entry points used by provider.c.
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
        register: unsafe extern "C" fn(u32, Object, Factory) -> i32 = {
            let address = symbol(c"VTRegisterVideoDecoderWithInfo")?;
            // SAFETY: provider.c registers one of two C factory functions with this SPI.
            unsafe { core::mem::transmute::<Context, unsafe extern "C" fn(u32, Object, Factory) -> i32>(address) }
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
    // SAFETY: The dyld callback verified the image name before resolution.
    if !unsafe { mhs_resolve() } || INITIALIZING.swap(true, Ordering::AcqRel) {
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

// SAFETY: provider.h's optional hook is installed once by the constructor
// before registering callbacks. Clients may only change it while quiescent.
#[unsafe(no_mangle)]
static mut mhp_note: Option<Note> = None;

/// # Safety
/// The engine lends a terminated message for this call.
unsafe extern "C" fn note(what: *const c_char, value: i32) {
    // SAFETY: The constructor's function lives for the life of the bundle.
    if let Some(log) = unsafe { mhp_note } {
        // SAFETY: No reference to the message escapes the logging call.
        unsafe { log(what, value) };
    }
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
unsafe extern "C" fn take(
    context: Context,
    _: Context,
    picture: &Sand,
    full_range: u32,
) -> Context {
    let pixels = Pixels::new(picture.depth, full_range, picture.width, picture.height);
    // SAFETY: The freshly allocated buffer has the requested dimensions and
    // two planes. The lock grants exclusive access through conversion, and
    // sand_convert validates both row strides before writing.
    unsafe {
        let Some(image) = fresh(context.cast(), pixels) else {
            return null_mut();
        };
        let vt = vt();
        let b = image.0.cast_mut();
        if (vt.CVPixelBufferLockBaseAddress)(b, 0) != 0 {
            return null_mut();
        }
        let out = Planes {
            plane: [
                (vt.CVPixelBufferGetBaseAddressOfPlane)(b, 0),
                (vt.CVPixelBufferGetBaseAddressOfPlane)(b, 1),
            ],
            stride: [
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(b, 0),
                (vt.CVPixelBufferGetBytesPerRowOfPlane)(b, 1),
            ],
        };
        let good = sand_convert(picture, &out, 0, picture.height);
        (vt.CVPixelBufferUnlockBaseAddress)(b, 0);
        if good { image.into_raw() } else { null_mut() }
    }
}

/// # Safety
/// Lend a live retained kept.h sample or the constructor's probe header.
unsafe fn crop(sample: Object) -> Crop {
    let k = sample.cast::<Kept>();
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
unsafe extern "C" fn software_open(context: Context, first: Object) -> Context {
    let p = context.cast::<Provider>();
    // SAFETY: mhs_open borrows the header and attributes during creation.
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
            return mhs_open(first, attributes.0);
        }
        if offer(p, crop.pixels) != 0 {
            return null_mut();
        }
        let vt = vt();
        let pool = (vt.VTDecoderSessionGetPixelBufferPool)((*p).session);
        if pool.is_null() {
            return null_mut();
        }
        mhs_open(first, (vt.CVPixelBufferPoolGetPixelBufferAttributes)(pool))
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
unsafe extern "C" fn software_take(
    context: Context,
    session: Context,
    sample: Context,
    status: &mut Status,
) -> Context {
    let p = context.cast::<Provider>();
    let mut result = 0;
    // SAFETY: mhs_take waits for completion and transfers a retained buffer.
    let b = unsafe { mhs_take(session, sample, &mut result) };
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
unsafe extern "C" fn emit(
    context: Context,
    token: Context,
    status: Status,
    taken: Context,
    asynchronous: bool,
) {
    // SAFETY: Read the session before emitting. Do not access the provider
    // afterward. The image is borrowed by VideoToolbox only through the call.
    unsafe {
        let session = (*context.cast::<Provider>()).session;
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

/// # Safety
/// The SPI passes a live initialized decoder, a session that remains valid
/// through invalidate, and a borrowed format. Start is serialized per object.
// SAFETY: This callback is installed in the version 2 class in provider_spi.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_start_session(object: Context, session: Context, format: Object) -> i32 {
    // SAFETY: CoreMedia owns the decoder and its derived storage.
    let vt = unsafe { vt() };
    // SAFETY: Start is the sole writer of the session and format.
    let p = unsafe { (vt.CMBaseObjectGetDerivedStorage)(object) };
    // SAFETY: The factory initialized the non-null storage before returning it.
    if p.is_null() || !unsafe { (*p).engine }.is_null() || session.is_null() || format.is_null() {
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
    let client = Client {
        context: p.cast(),
        take,
        emit,
        software_open,
        software_give: mhs_give,
        software_take,
        software_close: mhs_close,
        note,
    };
    let mut info = Info::default();
    // SAFETY: Start owns the engine slot. The new engine copies the client
    // and can synchronously request software attributes during creation.
    let (software, known, created) = unsafe {
        (*p).session = session;
        let data = CFDataGetBytePtr(header.0);
        let size = CFDataGetLength(header.0) as usize;
        let known = mhe_probe(data, size, &mut info) == Status::Ok;
        let software = (*p).software;
        let created = if software {
            mhe_create_software(data, size, &client, &raw mut (*p).engine) == Status::Ok
        } else {
            known && mhe_create(data, size, &client, &raw mut (*p).engine) == Status::Ok
        };
        (software, known, created)
    };
    drop(header);
    // SAFETY: On success the provider owns one retained format, otherwise
    // destroy any created engine before returning the failure to the caller.
    unsafe {
        let result = if !created {
            UNSUPPORTED
        } else if !known {
            0
        } else {
            offer(
                p,
                Pixels::new(info.depth, info.full_range, info.width, info.height),
            )
        };
        if result == 0 {
            (*p).format = CFRetain(format);
        } else if !(*p).engine.is_null() {
            mhe_destroy((*p).engine);
            (*p).engine = null_mut();
        }
        note(
            if software {
                c"start in software"
            } else {
                c"start"
            }
            .as_ptr(),
            result,
        );
        result
    }
}

/// # Safety
/// CoreMedia serializes teardown and keeps the object's derived storage live.
// SAFETY: This is the CMBaseClass invalidate slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_invalidate(object: Context) -> i32 {
    // SAFETY: Detach the engine before draining callbacks. Destruction also
    // handles calls from emit itself. Release the retained format only once.
    unsafe {
        let p = (vt().CMBaseObjectGetDerivedStorage)(object);
        let engine = (*p).engine;
        (*p).engine = null_mut();
        if !engine.is_null() {
            mhe_destroy(engine);
        }
        if !(*p).format.is_null() {
            CFRelease((*p).format);
        }
        (*p).format = null();
    }
    0
}

/// # Safety
/// CoreMedia supplies the final live reference before freeing the storage.
// SAFETY: This is the CMBaseClass finalize slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_finalize(object: Context) {
    // SAFETY: Finalization also works after an earlier invalidate.
    unsafe { mhp_invalidate(object) };
}

/// # Safety
/// Lend a live provider with an engine and a non-null new format description.
/// The caller serializes updates to this object's format.
unsafe fn change_format(p: *mut Provider, format: Object) -> Result<(), i32> {
    // SAFETY: The immutable hvcC bytes live through the parameter update.
    // Retain the new format before releasing the old one on success.
    unsafe {
        let header = copy_hvcc(format).ok_or(UNSUPPORTED)?;
        let status = mhe_parameters(
            (*p).engine,
            CFDataGetBytePtr(header.0),
            CFDataGetLength(header.0) as usize,
        );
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
// SAFETY: This is the VTVideoDecoderClass decodeFrame slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_decode(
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
        if (*p).engine.is_null() {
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
        (vt, (*p).engine, block)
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
    // through mhe_decode. Avoid accessing the provider after a nested emit.
    let status = unsafe {
        let reset = (vt.CMGetAttachment)(sample, *vt.reset, null_mut()) == kCFBooleanTrue;
        let engine_flags = decode_flags(flags, reset);
        if !info.is_null() && engine_flags & ASYNCHRONOUS != 0 {
            *info |= ASYNC_INFO;
        }
        let time = (vt.CMSampleBufferGetPresentationTimeStamp)(sample);
        let status = mhe_decode(engine, data, size, frame, shown(time), engine_flags);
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
// SAFETY: This is the finishDelayedFrames slot of the class.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_finish(object: Context) -> i32 {
    // SAFETY: The active engine drains all jobs before returning.
    unsafe {
        let engine = (*(vt().CMBaseObjectGetDerivedStorage)(object)).engine;
        if !engine.is_null() {
            mhe_finish(engine);
        }
    }
    0
}

/// # Safety
/// The active decoder and optional incoming format are borrowed for this call.
// SAFETY: canAcceptFormatDescription uses CoreFoundation's one-byte Boolean.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_accepts(object: Context, format: Object) -> u8 {
    // SAFETY: The active engine retains the old format. Both configuration
    // objects stay retained through their probes, which write all four fields.
    unsafe {
        let vt = vt();
        let p = (vt.CMBaseObjectGetDerivedStorage)(object);
        if (*p).engine.is_null()
            || format.is_null()
            || (vt.CMFormatDescriptionGetMediaSubType)(format)
                != (vt.CMFormatDescriptionGetMediaSubType)((*p).format)
        {
            return 0;
        }
        let (Some(new), Some(old)) = (copy_hvcc(format), copy_hvcc((*p).format)) else {
            return 0;
        };
        let mut a = Info::default();
        let mut b = Info::default();
        u8::from(
            mhe_probe(
                CFDataGetBytePtr(new.0),
                CFDataGetLength(new.0) as usize,
                &mut a,
            ) == Status::Ok
                && mhe_probe(
                    CFDataGetBytePtr(old.0),
                    CFDataGetLength(old.0) as usize,
                    &mut b,
                ) == Status::Ok
                && a == b,
        )
    }
}

/// # Safety
/// Supply a live decoder, valid key and writable CFTypeRef result on success.
// SAFETY: This matches the CMBaseClass copyProperty callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_copy_property(
    object: Context,
    key: Object,
    _: Object,
    out: *mut Object,
) -> i32 {
    // SAFETY: The object owns its engine during this query. Transfer a +1
    // reference to the caller for the one supported property.
    unsafe {
        let vt = vt();
        if CFEqual(key, *vt.using) == 0 {
            return PROPERTY_NOT_SUPPORTED;
        }
        let engine = (*(vt.CMBaseObjectGetDerivedStorage)(object)).engine;
        let software = !engine.is_null() && mhe_in_software(engine);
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
// SAFETY: This matches the copySupportedPropertyDictionary class slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_copy_supported(_: Context, out: *mut Object) -> i32 {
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
        if !supports(codec, software) || mhs_making() || (!software && !mhe_available()) {
            if !software {
                note(c"factory refused".as_ptr(), codec as i32);
            }
            return UNSUPPORTED;
        }
    }
    // SAFETY: mhp_table starts with CMBaseVTable and reserves exactly the
    // checked Provider size. CoreMedia returns aligned, exclusive storage.
    unsafe {
        let vt = vt();
        let mut object = null_mut();
        let result = (vt.CMDerivedObjectCreate)(
            allocator,
            (&raw const mhp_table).cast(),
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
            engine: null_mut(),
            format: null(),
            software,
            offered: Pixels::default(),
        });
        out.write(object);
    }
    0
}

/// # Safety
/// Use the factory contract documented by make.
unsafe extern "C" fn factory(codec: u32, allocator: Object, out: *mut Context) -> i32 {
    // SAFETY: Forward the system allocator and output unchanged.
    unsafe { make(codec, allocator, out, false) }
}

/// # Safety
/// Use the factory contract documented by make.
unsafe extern "C" fn software_factory(codec: u32, allocator: Object, out: *mut Context) -> i32 {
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
            }
            .as_ptr(),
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
            && mhe_available()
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
unsafe extern "C" fn image_added(header: Object, _: isize) {
    // SAFETY: dladdr returns a borrowed terminated path or null.
    let path = unsafe { mhp_image_name(header) };
    // SAFETY: The image name remains live through this callback.
    if !path.is_null() && hook::is_videotoolbox(unsafe { CStr::from_ptr(path) }) {
        enroll();
    }
}

// SAFETY: provider.h exposes this no-argument initializer.
#[unsafe(no_mangle)]
extern "C" fn mhp_install() {
    // SAFETY: dyld takes a process-lifetime C callback, including for images
    // already mapped when the Metal plug-in was loaded.
    unsafe { _dyld_register_func_for_add_image(image_added) };
}

/// # Safety
/// The plug-in constructor passes a nullable terminated process name and a
/// process-lifetime logging callback before any provider call is possible.
// SAFETY: provider_spi.c invokes this once at load time.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhp_start(program: *const c_char, log: Note) {
    // SAFETY: A non-null getprogname result is terminated and borrowed here.
    let name = (!program.is_null()).then(|| unsafe { CStr::from_ptr(program) });
    if hook::install_in(name) {
        // SAFETY: Only the constructor writes the note hook, before publication.
        unsafe { mhp_note = Some(log) };
        mhp_install();
    }
}
