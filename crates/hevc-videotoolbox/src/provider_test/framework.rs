//! The process exports the provider's dlsym names. Direct Rust fixtures
//! supply process, logger and image data to the same class records.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    reason = "Match the CoreFoundation, CoreMedia and VideoToolbox symbols"
)]

use super::{Api, Context, Factory, Object, Provider};
use crate::Report;
use crate::engine_client::Status;
use crate::session::Client;
use crate::software::Time;
use core::cell::{RefCell, UnsafeCell};
use core::ffi::{CStr, c_char};
use core::mem::{offset_of, size_of};
use core::ptr::null;
use core::sync::atomic::{AtomicPtr, Ordering};
use std::sync::OnceLock;

// Stable, opaque identities. No provider borrow can alias the script's bookkeeping.
const YES: usize = 0;
const NO: usize = 1;
const ATOMS: usize = 2;
pub(crate) const DATA: usize = 3;
const ARRAY: usize = 4;
pub(crate) const ORIGINAL: usize = 5;
pub(crate) const CHANGED: usize = 6;
pub(crate) const ATTRIBUTES: usize = 7;
pub(crate) const SOURCE: usize = 8;
pub(crate) const OUTPUT: usize = 9;
const TEMPORARIES: usize = 10;
const COUNT: usize = TEMPORARIES + 12;
pub(crate) const SESSION: usize = COUNT;
const POOL: usize = COUNT + 1;
pub(crate) const TOKEN: usize = COUNT + 2;
pub(crate) const ENGINE: usize = COUNT + 3;
pub(crate) const SOFTWARE: usize = COUNT + 4;
static HANDLES: [u8; COUNT + 5] = [0; COUNT + 5];

pub(crate) const fn handle(index: usize) -> Context {
    (&raw const HANDLES[index]).cast_mut().cast()
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Value {
    pub refs: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    number: i32,
    name: Object,
    hardware: bool,
}

impl Default for Report {
    fn default() -> Self {
        // SAFETY: The report contains only integers and arrays of bytes.
        unsafe { core::mem::zeroed() }
    }
}

#[derive(Default)]
pub(crate) struct Script {
    pub report: Report,
    pub values: [Value; COUNT],
    pub factories: [Option<Factory>; 5],
    pub client: Option<Client>,
    pub available: bool,
    pub making: bool,
    pub resolved: bool,
    pub in_software: bool,
    pub fail_number: bool,
    pub fail_dictionary: usize,
    pub multiview: bool,
    pub alpha: bool,
    pub entries: isize,
    pub subtype: u32,
    pub segmented: bool,
    pub copy_fails: bool,
    pub reset: bool,
    pub count: isize,
    pub size: usize,
    pub presentation: Time,
    pub new_format: Object,
    pub offer_error: i32,
    pub wrong_pool: bool,
    pub parameter_result: Option<Status>,
    pub software_result: i32,
}

impl Script {
    pub(crate) fn value(&self, object: Object) -> Value {
        self.values[object.addr().wrapping_sub(HANDLES.as_ptr().addr())]
    }

    fn temporary(&mut self, value: Value) -> Object {
        let index = (TEMPORARIES..COUNT)
            .find(|&i| self.values[i].refs == 0)
            .expect("all twelve temporary objects are retained");
        self.values[index] = Value { refs: 1, ..value };
        handle(index)
    }

    pub(crate) fn check_releases(&self) {
        for i in [YES, NO, DATA, SOURCE, OUTPUT]
            .into_iter()
            .chain(TEMPORARIES..COUNT)
        {
            assert_eq!(self.values[i].refs, 0, "object {i}");
        }
    }
}

thread_local! {
    static SCRIPT: RefCell<Script> = RefCell::new(Script {
        subtype: u32::from_be_bytes(*b"hvc1"),
        count: 1,
        size: 4,
        ..Script::default()
    });
    // These objects stay at fixed addresses across nested calls. Keep them
    // outside the RefCell because CoreMedia lends raw pointers to the provider.
    static STORAGE: UnsafeCell<[u64; 5]> = const { UnsafeCell::new([0; 5]) };
    static CONFIG: UnsafeCell<u8> = const { UnsafeCell::new(1) };
    static WHOLE: UnsafeCell<[[u8; 96]; 2]> = const { UnsafeCell::new([[0; 96]; 2]) };
    static PLANES: UnsafeCell<[[u8; 96]; 2]> = const { UnsafeCell::new([[0; 96]; 2]) };
}

pub(crate) fn script<R>(f: impl FnOnce(&mut Script) -> R) -> R {
    SCRIPT.with_borrow_mut(f)
}

pub(crate) fn storage() -> Context {
    STORAGE.with(|slot| slot.get().cast())
}

pub(crate) fn config() -> *mut u8 {
    CONFIG.with(UnsafeCell::get)
}

pub(crate) fn planes(source: bool) -> *mut [[u8; 96]; 2] {
    let buffer = if source { &WHOLE } else { &PLANES };
    buffer.with(UnsafeCell::get)
}

pub(crate) fn plane(source: bool, index: usize) -> *mut u8 {
    assert!(index < 2);
    planes(source).cast::<u8>().wrapping_add(index * 96)
}

pub(crate) static BYTES: [u8; 5] = *b"HEVC\0";
pub(crate) const SAMPLE: Object = BYTES.as_ptr().cast();

// The constructor runs on the process's initial thread, before the test
// harness starts its worker. The installation check must cover both threads.
static PROGRAM: AtomicPtr<c_char> = AtomicPtr::new(c"WindowServer".as_ptr().cast_mut());
pub(super) static ADDED: OnceLock<unsafe fn(Object, isize)> = OnceLock::new();

pub(super) fn quicktime() {
    PROGRAM.store(c"QuickTime Player".as_ptr().cast_mut(), Ordering::Relaxed);
}

pub(super) unsafe fn _dyld_register_func_for_add_image(callback: unsafe fn(Object, isize)) {
    assert!(ADDED.set(callback).is_ok());
}

pub(super) const mhp_hvcc: Object = c"hvcC".as_ptr().cast();
pub(super) const mhp_lhvc: Object = c"lhvC".as_ptr().cast();
pub(super) const mhp_info_keys: [Object; 3] = [
    c"CMClassImplementationID".as_ptr().cast(),
    c"VTIsHardwareAccelerated".as_ptr().cast(),
    c"VTRating".as_ptr().cast(),
];
pub(super) const mhp_names: [Object; 5] = [
    c"io.github.cosmo.pectin.hevc.hvc1".as_ptr().cast(),
    c"io.github.cosmo.pectin.hevc.hev1".as_ptr().cast(),
    c"io.github.cosmo.pectin.hevc.hev1.pq".as_ptr().cast(),
    c"io.github.cosmo.pectin.hevc.hev1.software".as_ptr().cast(),
    c"io.github.cosmo.pectin.hevc.hev1.software.pq"
        .as_ptr()
        .cast(),
];

pub(super) fn getprogname() -> *const c_char {
    PROGRAM.load(Ordering::Relaxed)
}

pub(super) unsafe fn dladdr(header: Object, image: *mut super::Image) -> i32 {
    if header.is_null() {
        return 0;
    }
    // SAFETY: The script lends a single path pointer as its image header.
    // The provider supplies writable storage for the path field.
    unsafe { (&raw mut (*image).name).write(header.cast::<*const c_char>().read()) };
    1
}

static LOG: u8 = 0;

pub(super) unsafe fn os_log_create(subsystem: *const c_char, category: *const c_char) -> Context {
    // SAFETY: The logger passes two static string literals.
    unsafe {
        assert_eq!(CStr::from_ptr(subsystem), c"io.github.cosmo.pectin.hevc");
        assert_eq!(CStr::from_ptr(category), c"decoder");
    }
    (&raw const LOG).cast_mut().cast()
}

pub(super) unsafe fn mhp_log(log: Context, app: *const c_char, what: *const c_char, value: i32) {
    assert_eq!(log, (&raw const LOG).cast_mut().cast());
    assert_eq!(app, PROGRAM.load(Ordering::Relaxed).cast_const());
    assert!(!what.is_null());
    // SAFETY: The provider lends a CStr through the logging call.
    let message = unsafe { CStr::from_ptr(what).to_bytes() };
    if message.starts_with(b"registered") {
        assert_eq!(value, 0);
    } else {
        assert!(message.starts_with(b"start") || message == b"factory refused");
    }
    script(|s| s.report.notes += 1);
}

pub(crate) const kCFBooleanTrue: Object = handle(YES);
pub(crate) const kCFBooleanFalse: Object = handle(NO);
pub(super) static kCFTypeDictionaryKeyCallBacks: u8 = 1;
pub(super) static kCFTypeDictionaryValueCallBacks: u8 = 2;

// Each exported key is a thin pointer. Lookup returns the address of
// the pointer, and the framework receives the string it references.
macro_rules! keys {
    ($($field:ident => $key:ident = $bytes:literal),+ $(,)?) => {
        $(
            // SAFETY: This executable supplies the sole definition of each key.
            #[unsafe(no_mangle)]
            static $key: &[u8; $bytes.len()] = $bytes;
        )+

        pub(super) fn check_keys(api: &Api) {
            $(assert_eq!(api.$field, (&raw const $key).cast(), stringify!($key));)+
        }
    };
}

keys! {
    format => kCVPixelBufferPixelFormatTypeKey = b"format\0",
    width => kCVPixelBufferWidthKey = b"width\0",
    height => kCVPixelBufferHeightKey = b"height\0",
    surface => kCVPixelBufferIOSurfacePropertiesKey = b"surface\0",
    atoms => kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms = b"atoms\0",
    alpha => kCMFormatDescriptionExtension_ContainsAlphaChannel = b"alpha\0",
    reset => kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding = b"reset\0",
    using => kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder = b"hardware\0",
}

pub(crate) fn CFRetain(value: Object) -> Object {
    assert!(!value.is_null());
    script(|s| s.values[value.addr().wrapping_sub(HANDLES.as_ptr().addr())].refs += 1);
    value
}

pub(crate) unsafe fn CFRelease(value: Object) {
    script(|s| {
        assert!(s.value(value).refs > 0);
        s.values[value.addr().wrapping_sub(HANDLES.as_ptr().addr())].refs -= 1;
    });
}

pub(super) unsafe fn CFNumberCreate(allocator: Object, kind: isize, value: *const i32) -> Object {
    assert!(allocator.is_null() && kind == 9);
    script(|s| {
        if s.fail_number {
            return null();
        }
        // SAFETY: The provider lends one initialized integer for this call.
        let number = unsafe { *value };
        s.temporary(Value {
            number,
            ..Value::default()
        })
    })
}

pub(super) unsafe fn CFDictionaryCreate(
    allocator: Object,
    keys: *const Object,
    values: *const Object,
    count: isize,
    kc: Object,
    vc: Object,
) -> Object {
    assert!(allocator.is_null());
    assert_eq!(kc, (&raw const kCFTypeDictionaryKeyCallBacks).cast());
    assert_eq!(vc, (&raw const kCFTypeDictionaryValueCallBacks).cast());
    script(|s| {
        if s.fail_dictionary != 0 {
            s.fail_dictionary -= 1;
            if s.fail_dictionary == 0 {
                return null();
            }
        }
        // Snapshot numbers and strings before the provider drops the temporaries.
        let mut dict = Value::default();
        for i in 0..usize::try_from(count).unwrap() {
            // SAFETY: Each borrowed array has count elements. CFSTR and mock keys
            // are terminated strings. The empty dictionary needs neither array.
            let (key, value) = unsafe { (CStr::from_ptr((*keys.add(i)).cast()), *values.add(i)) };
            match key.to_bytes() {
                b"CMClassImplementationID" => dict.name = value,
                b"VTIsHardwareAccelerated" => dict.hardware = value == kCFBooleanTrue,
                b"VTRating" => dict.number = s.value(value).number,
                b"format" => dict.format = s.value(value).number as u32,
                b"width" => dict.width = s.value(value).number as u32,
                b"height" => dict.height = s.value(value).number as u32,
                b"surface" | b"hardware" => assert_ne!(s.value(value).refs, 0),
                _ => panic!("unexpected key {key:?}"),
            }
        }
        s.temporary(dict)
    })
}

pub(super) unsafe fn CFEqual(a: Object, b: Object) -> u8 {
    // SAFETY: Property names come from the script and mock string globals.
    unsafe { u8::from(CStr::from_ptr(a.cast()) == CStr::from_ptr(b.cast())) }
}

pub(super) fn CFGetTypeID(value: Object) -> usize {
    if value == handle(ATOMS) {
        1
    } else if value == handle(ARRAY) {
        2
    } else if value == handle(DATA) {
        3
    } else {
        4
    }
}

pub(super) fn CFDictionaryGetTypeID() -> usize {
    1
}
pub(super) fn CFArrayGetTypeID() -> usize {
    2
}
pub(super) fn CFDataGetTypeID() -> usize {
    3
}

pub(super) unsafe fn CFDictionaryContainsKey(dict: Object, key: Object) -> u8 {
    assert_eq!(dict, handle(ATOMS));
    // SAFETY: The native adapter supplies a CFSTR literal.
    assert_eq!(unsafe { CStr::from_ptr(key.cast()) }, c"lhvC");
    script(|s| u8::from(s.multiview))
}

pub(super) unsafe fn CFDictionaryGetValue(dict: Object, key: Object) -> Object {
    assert_eq!(dict, handle(ATOMS));
    // SAFETY: The native adapter supplies a CFSTR literal.
    assert_eq!(unsafe { CStr::from_ptr(key.cast()) }, c"hvcC");
    script(|s| handle(if s.entries != 0 { ARRAY } else { DATA }))
}

pub(super) fn CFArrayGetCount(array: Object) -> isize {
    assert_eq!(array, handle(ARRAY));
    script(|s| s.entries)
}

pub(super) fn CFArrayGetValueAtIndex(array: Object, index: isize) -> Object {
    assert_eq!(array, handle(ARRAY));
    assert_eq!(index, 0);
    handle(DATA)
}

pub(super) fn CFDataGetBytePtr(data: Object) -> *const u8 {
    assert_eq!(data, handle(DATA));
    script(|s| assert_ne!(s.values[DATA].refs, 0));
    config()
}

pub(super) fn CFDataGetLength(data: Object) -> isize {
    assert_eq!(data, handle(DATA));
    1
}

// The addresses must be present in the real dynamic symbol table. The
// resolver also checks their identities before installing Rust callbacks.
macro_rules! exports {
    ($(fn $name:ident ($($arg:ident : $ty:ty),* $(,)?) $(-> $result:ty)? $body:block)+) => {
        $(
            // SAFETY: This isolated executable owns each dlsym name. The caller
            // uses the typed Rust function and supplies the SDK's pointer lifetimes.
            #[unsafe(no_mangle)]
            pub(super) unsafe fn $name($($arg: $ty),*) $(-> $result)? $body
        )+
    };
}

// Independent prefixes of the complete class records advertised to the system.
#[repr(C)]
pub(super) struct VTable {
    reserved: Object,
    base: *const Base,
    decoder: *const Decoder,
}

#[repr(C)]
struct Base {
    version: u64,
    storage: usize,
    unused: Object,
    invalidate: Object,
    finalize: Object,
    debug: Object,
    copy_property: Object,
}

#[repr(C)]
struct Decoder {
    version: u64,
    start_session: Object,
    decode: Object,
    copy_supported: Object,
    unused: [Object; 2],
    accepts: Object,
    finish: Object,
}

const _: () = {
    assert!(size_of::<VTable>() == 24);
    assert!(offset_of!(VTable, base) == 8 && offset_of!(VTable, decoder) == 16);
    assert!(size_of::<Base>() == 56 && offset_of!(Base, storage) == 8);
    assert!(offset_of!(Base, invalidate) == 24 && offset_of!(Base, finalize) == 32);
    assert!(offset_of!(Base, copy_property) == 48);
    assert!(size_of::<Decoder>() == 64 && offset_of!(Decoder, start_session) == 8);
    assert!(offset_of!(Decoder, decode) == 16 && offset_of!(Decoder, copy_supported) == 24);
    assert!(offset_of!(Decoder, accepts) == 48 && offset_of!(Decoder, finish) == 56);
};

exports! {
    fn VTRegisterVideoDecoderWithInfo(codec: u32, info: Object, factory: Factory) -> i32 {
        // The hardware service is available only after software registration.
        let order = [3, 4, 0, 1, 2];
        let types = [*b"hvc1", *b"hev1", *b"dvhe", *b"hev1", *b"dvhe"];
        let names = [
            c"io.github.cosmo.pectin.hevc.hvc1",
            c"io.github.cosmo.pectin.hevc.hev1",
            c"io.github.cosmo.pectin.hevc.hev1.pq",
            c"io.github.cosmo.pectin.hevc.hev1.software",
            c"io.github.cosmo.pectin.hevc.hev1.software.pq",
        ];
        script(|s| {
            let i = order[s.report.registered as usize];
            s.report.registered += 1;
            let dict = s.value(info);
            assert_eq!(codec, u32::from_be_bytes(types[i]));
            assert!(!dict.name.is_null());
            // SAFETY: The registration dictionary copied a static CFSTR literal.
            assert_eq!(unsafe { CStr::from_ptr(dict.name.cast()) }, names[i]);
            assert_eq!(dict.hardware, i < 3);
            assert_eq!(dict.number, if i < 3 { 1000 } else { 100 });
            s.factories[i] = Some(factory);
        });
        0
    }

    fn VTVideoDecoderGetClassID() -> Context { handle(ENGINE) }

    fn CMDerivedObjectCreate(allocator: Object, table: Object, class: Context, out: *mut Context) -> i32 {
        assert!(allocator.is_null());
        assert_eq!(class, handle(ENGINE));
        assert_eq!(table, (&raw const super::classes::TABLE).cast());
        // SAFETY: The provider defines static, immutable class records. The
        // declarations above cover exactly the slots read by this comparison.
        let (base, decoder) = unsafe {
            let table = &*table.cast::<VTable>();
            assert!(table.reserved.is_null());
            (&*table.base, &*table.decoder)
        };
        assert_eq!(base.version, 1);
        assert_eq!(decoder.version, 2);
        assert_eq!(base.storage, 40);
        assert_eq!(base.invalidate, super::mhp_invalidate as Object);
        assert_eq!(base.finalize, super::mhp_finalize as Object);
        assert_eq!(base.copy_property, super::mhp_copy_property as Object);
        assert_eq!(decoder.start_session, super::mhp_start_session as Object);
        assert_eq!(decoder.decode, super::mhp_decode as Object);
        assert_eq!(decoder.copy_supported, super::mhp_copy_supported as Object);
        assert_eq!(decoder.accepts, super::mhp_accepts as Object);
        assert_eq!(decoder.finish, super::mhp_finish as Object);
        // SAFETY: Only one object is live. The factory initializes its aligned
        // forty bytes before first access and lends a separate output pointer.
        unsafe {
            storage().cast::<u8>().write_bytes(0xff, 40);
            out.write(storage());
        }
        0
    }

    fn CMBaseObjectGetDerivedStorage(object: Context) -> *mut Provider {
        assert_eq!(object, storage());
        storage().cast()
    }

    fn CMFormatDescriptionGetExtension(format: Object, key: Object) -> Object {
        assert!(format == handle(ORIGINAL) || format == handle(CHANGED));
        if key == kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms.as_ptr().cast() {
            return handle(ATOMS);
        }
        assert_eq!(key, kCMFormatDescriptionExtension_ContainsAlphaChannel.as_ptr().cast());
        script(|s| if s.alpha { kCFBooleanTrue } else { kCFBooleanFalse })
    }

    fn CMFormatDescriptionGetMediaSubType(format: Object) -> u32 {
        assert!(format == handle(ORIGINAL) || format == handle(CHANGED));
        script(|s| s.subtype)
    }

    fn CMFormatDescriptionEqual(a: Object, b: Object) -> u8 {
        u8::from(a == b)
    }

    fn CMSampleBufferGetDataBuffer(sample: Object) -> Object {
        assert_eq!(sample, SAMPLE);
        SAMPLE
    }

    fn CMSampleBufferGetFormatDescription(sample: Object) -> Object {
        assert_eq!(sample, SAMPLE);
        script(|s| s.new_format)
    }

    fn CMSampleBufferGetNumSamples(sample: Object) -> isize {
        assert_eq!(sample, SAMPLE);
        script(|s| s.count)
    }

    fn CMSampleBufferGetPresentationTimeStamp(sample: Object) -> Time {
        assert_eq!(sample, SAMPLE);
        script(|s| Time {
            value: s.presentation.value,
            scale: s.presentation.scale,
            flags: s.presentation.flags,
            epoch: s.presentation.epoch,
        })
    }

    fn CMGetAttachment(sample: Object, key: Object, mode: *mut u32) -> Object {
        assert_eq!(sample, SAMPLE);
        assert_eq!(key, kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding.as_ptr().cast());
        assert!(mode.is_null());
        script(|s| if s.reset { kCFBooleanTrue } else { null() })
    }

    fn CMBlockBufferGetDataLength(block: Object) -> usize {
        assert_eq!(block, SAMPLE);
        script(|s| s.size)
    }

    fn CMBlockBufferGetDataPointer(block: Object, offset: usize, part: *mut usize, total: *mut usize, out: *mut *const u8) -> i32 {
        assert_eq!(block, SAMPLE);
        assert!(offset == 0 && total.is_null());
        let length = script(|s| if s.segmented { 2 } else { s.size });
        assert!(length <= BYTES.len());
        // SAFETY: The caller supplies distinct writable output slots. The
        // contiguous bytes belong to the static sample for the entire call.
        unsafe {
            part.write(length);
            out.write(BYTES.as_ptr());
        }
        0
    }

    fn CMBlockBufferCopyDataBytes(block: Object, offset: usize, length: usize, dest: Context) -> i32 {
        assert_eq!(block, SAMPLE);
        assert!(offset == 0 && length == 4);
        // SAFETY: The provider allocated length bytes disjoint from BYTES.
        unsafe { dest.cast::<u8>().copy_from_nonoverlapping(BYTES.as_ptr(), length) };
        script(|s| {
            s.report.copies += 1;
            if s.copy_fails { -1 } else { 0 }
        })
    }

    fn VTDecoderSessionSetPixelBufferAttributes(session: Context, dict: Object) -> i32 {
        assert_eq!(session, handle(SESSION));
        script(|s| {
            let value = s.value(dict);
            s.report.offers += 1;
            s.report.format = value.format;
            s.report.width = value.width;
            s.report.height = value.height;
            s.offer_error
        })
    }

    fn VTDecoderSessionGetPixelBufferPool(session: Context) -> Context {
        assert_eq!(session, handle(SESSION));
        handle(POOL)
    }

    fn CVPixelBufferPoolGetPixelBufferAttributes(pool: Context) -> Object {
        assert_eq!(pool, handle(POOL));
        handle(ATTRIBUTES)
    }

    fn CVPixelBufferPoolCreatePixelBuffer(allocator: Object, pool: Context, out: *mut Context) -> i32 {
        assert!(allocator.is_null());
        assert_eq!(pool, handle(POOL));
        script(|s| {
            let value = &mut s.values[OUTPUT];
            assert_eq!(value.refs, 0);
            value.format = s.report.format;
            value.width = s.report.width + u32::from(s.wrong_pool);
            value.height = s.report.height;
        });
        // SAFETY: The caller lends a writable pixel buffer result.
        unsafe { out.write(CFRetain(handle(OUTPUT)).cast_mut()) };
        0
    }

    fn CVPixelBufferLockBaseAddress(buffer: Context, flags: u64) -> i32 {
        assert!((buffer == handle(SOURCE) && flags == 1) || (buffer == handle(OUTPUT) && flags == 0));
        script(|s| s.report.locks += 1);
        0
    }

    fn CVPixelBufferUnlockBaseAddress(buffer: Context, flags: u64) -> i32 {
        assert!((buffer == handle(SOURCE) && flags == 1) || (buffer == handle(OUTPUT) && flags == 0));
        script(|s| s.report.unlocks += 1);
        0
    }

    fn CVPixelBufferGetBaseAddressOfPlane(buffer: Context, index: usize) -> *mut u8 {
        script(|s| assert!(s.report.locks > s.report.unlocks));
        plane(buffer == handle(SOURCE), index)
    }

    fn CVPixelBufferGetBytesPerRowOfPlane(buffer: Context, index: usize) -> usize {
        assert!(index < 2 && (buffer == handle(SOURCE) || buffer == handle(OUTPUT)));
        16
    }

    fn CVPixelBufferGetPixelFormatType(buffer: Context) -> u32 {
        script(|s| s.value(buffer).format)
    }

    fn CVPixelBufferGetWidth(buffer: Context) -> usize {
        script(|s| s.value(buffer).width as usize)
    }

    fn CVPixelBufferGetHeight(buffer: Context) -> usize {
        script(|s| s.value(buffer).height as usize)
    }

    fn CVBufferRemoveAllAttachments(buffer: Context) {
        assert_eq!(buffer, handle(SOURCE));
        script(|s| s.report.removed += 1);
    }

    fn VTDecoderSessionEmitDecodedFrame(session: Context, frame: Context, status: i32, flags: u32, image: Context) -> i32 {
        assert_eq!(session, handle(SESSION));
        assert_eq!(frame, handle(TOKEN));
        script(|s| {
            assert!(image.is_null() || s.value(image).refs == 1);
            s.report.emissions += 1;
            s.report.info = flags;
            s.report.status = status;
        });
        0
    }
}
