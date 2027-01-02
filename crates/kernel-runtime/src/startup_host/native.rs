//! Darwin process entry, XNU calls and the simulated first driver data word.
#![allow(
    unsafe_code,
    reason = "native startup entry point and XNU test bindings"
)]

use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::{RESULT, record, scenario};

const KEPT_SITES: usize = 16_384;
static mut SITES: [u64; KEPT_SITES] = [0; KEPT_SITES];
static mut NAME: [c_char; 32] = [0; 32];
static mut DEVICE: u32 = 0;
static mut FLAGS: u32 = 0;

// SAFETY: These symbols supply the two aligned, zero-initialized pointer
// slots the driver and the add-on reference. Neither address changes.
#[unsafe(export_name = "pectin_kept_sites")]
static KEPT: AtomicPtr<u64> = AtomicPtr::new(ptr::null_mut());
// SAFETY: The add-on checks only the address of the kext lock slot.
#[unsafe(export_name = "kpi_OSKext_sKextLock")]
pub(super) static mut KEXT_LOCK: *mut c_void = ptr::null_mut();

// SAFETY: This is the real entry in kernel/runtime/root_search.cpp,
// linked separately against the same driver headers as the kernel.
unsafe extern "C" {
    fn pectin_find_bsd_root(
        name: *mut c_char,
        capacity: u32,
        device: *mut u32,
        flags: *mut u32,
    ) -> i32;
}

// SAFETY: The Darwin process supplies argc valid C strings in argv.
#[unsafe(export_name = "main")]
unsafe extern "C" fn process_main(argc: i32, argv: *const *const c_char) -> i32 {
    assert_eq!(argc, 2);
    // SAFETY: The second argument is a live, terminated scenario name.
    let argument = unsafe { CStr::from_ptr(*argv.add(1)) };
    crate::run(argument.to_str().unwrap());
    0
}

fn name() -> *mut c_char {
    (&raw mut NAME).cast()
}

pub(super) fn search(named: bool, capacity: u32) -> i32 {
    assert!(capacity <= 32);
    let buffer = if named { name() } else { ptr::null_mut() };
    // SAFETY: The single startup thread lends disjoint static outputs.
    // A null name or zero capacity exercises the original unnamed lookup.
    unsafe { pectin_find_bsd_root(buffer, capacity, &raw mut DEVICE, &raw mut FLAGS) }
}

pub(super) fn check_sites(enabled: bool) {
    let table = KEPT.load(Ordering::Acquire);
    if enabled {
        assert_eq!(table, (&raw mut SITES).cast::<u64>());
        // SAFETY: Publication finished and no EL1 reader writes these
        // initialized words in the host process.
        let words = unsafe { std::slice::from_raw_parts(table, KEPT_SITES) };
        assert_eq!(words.iter().filter(|&&word| word == 0).count(), KEPT_SITES);
    } else {
        assert!(table.is_null());
    }
}

pub(super) fn check_name(path: *const c_char) {
    assert_eq!(path, name().cast_const());
}

fn check_path(path: *const c_char) {
    check_name(path);
    // SAFETY: Root lookup populated this static buffer including its NUL.
    assert_eq!(unsafe { CStr::from_ptr(path) }, c"disk0s4");
}

// SAFETY: Native startup asks for one signed 32-bit boot argument.
#[unsafe(export_name = "kpi_PE_parse_boot_argn")]
unsafe extern "C" fn parse(key: *const c_char, value: *mut c_void, size: i32) -> i32 {
    // SAFETY: XNU receives a static C string and a writable integer slot.
    assert_eq!(unsafe { CStr::from_ptr(key) }, c"pectin_pi5");
    assert_eq!(size as usize, size_of::<i32>());
    record("check");
    let mode = match scenario() {
        "disabled" => 0,
        "wrong" => 2,
        _ => 1,
    };
    // SAFETY: The driver supplied the aligned integer checked above.
    unsafe { value.cast::<i32>().write(mode) };
    i32::from(scenario() != "absent")
}

// SAFETY: The real driver must forward this workload's original pointers.
#[unsafe(export_name = "kpi_IOFindBSDRoot")]
unsafe extern "C" fn lookup(
    buffer: *mut c_char,
    size: u32,
    device: *mut u32,
    flags: *mut u32,
) -> i32 {
    assert!(buffer.is_null() || buffer == name());
    assert!(size == 0 || size == 32);
    assert_eq!(device, &raw mut DEVICE);
    assert_eq!(flags, &raw mut FLAGS);
    if !buffer.is_null() && size != 0 {
        let disk = c"disk0s4";
        // SAFETY: The 32-byte destination is distinct from this literal
        // and holds the entire name and its terminator.
        unsafe { ptr::copy_nonoverlapping(disk.as_ptr(), buffer, disk.count_bytes() + 1) };
    }
    record("lookup");
    RESULT.load(Ordering::Relaxed)
}

// SAFETY: The caller passes the static host extension identifier.
#[unsafe(export_name = "kpi_OSKextLoadKextWithIdentifier")]
unsafe extern "C" fn load(id: *const c_char) -> i32 {
    // SAFETY: The identifier is a terminated literal from root_search.cpp.
    assert_eq!(unsafe { CStr::from_ptr(id) }, c"com.apple.filesystems.acfs");
    if record("host") {
        0
    } else {
        0xdc00_8001u32 as i32
    }
}

// SAFETY: The diagnostic sink deliberately ignores the borrowed arguments.
#[unsafe(export_name = "pectin_darwin_iolog_tramp")]
extern "C" fn log(_: *const c_char, _: *const u64, _: usize) {}

// SAFETY: The native startup path allocates this table once, before publication.
#[unsafe(export_name = "kpi_IOMallocData")]
unsafe extern "C" fn allocate(size: usize) -> *mut c_void {
    assert_eq!(size, KEPT_SITES * size_of::<u64>());
    assert!(KEPT.load(Ordering::Acquire).is_null());
    let table = &raw mut SITES;
    // SAFETY: This single caller still owns the entire unpublished table.
    unsafe { table.write_bytes(0xff, 1) };
    table.cast()
}

// SAFETY: Native startup reports a successful name write even on failed lookup.
#[unsafe(export_name = "_ZN6pectin7bootdev13root_resolvedEPKc")]
extern "C" fn resolved(path: *const c_char) -> u64 {
    check_path(path);
    record("media");
    crate::MEDIA
}
