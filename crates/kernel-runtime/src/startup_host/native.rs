//! Scripted XNU calls and the simulated first driver data word.
#![allow(unsafe_code, reason = "the simulated XNU pointer contracts")]

use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::{RESULT, record, scenario};

const KEPT_SITES: usize = 16_384;
static mut SITES: [u64; KEPT_SITES] = [0; KEPT_SITES];
static mut NAME: [c_char; 32] = [0; 32];
static mut DEVICE: u32 = 0;
static mut FLAGS: u32 = 0;

static KEPT: AtomicPtr<u64> = AtomicPtr::new(ptr::null_mut());
pub(crate) static mut KEXT_LOCK: *mut c_void = ptr::null_mut();

pub(crate) fn publish_sites(table: *mut u64) {
    KEPT.store(table, Ordering::Release);
}

fn name() -> *mut c_char {
    (&raw mut NAME).cast()
}

pub(super) fn search(named: bool, capacity: u32) -> i32 {
    assert!(capacity <= 32);
    let buffer = if named { name() } else { ptr::null_mut() };
    // SAFETY: The single startup thread lends disjoint static outputs.
    // A null name or zero capacity exercises the original unnamed lookup.
    unsafe { crate::discovery::find(buffer, capacity, &raw mut DEVICE, &raw mut FLAGS) }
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

pub(crate) unsafe fn parse(key: *const c_char, value: *mut c_void, size: i32) -> i32 {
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

pub(crate) unsafe fn lookup(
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

pub(crate) unsafe fn load(id: *const c_char) -> i32 {
    // SAFETY: The identifier is a terminated literal from discovery.rs.
    assert_eq!(unsafe { CStr::from_ptr(id) }, c"com.apple.filesystems.acfs");
    if record("host") {
        0
    } else {
        0xdc00_8001u32 as i32
    }
}

pub(crate) fn log(_: &CStr, _: &[u64]) {}

pub(crate) unsafe fn allocate(size: usize) -> *mut c_void {
    assert_eq!(size, KEPT_SITES * size_of::<u64>());
    assert!(KEPT.load(Ordering::Acquire).is_null());
    let table = &raw mut SITES;
    // SAFETY: This single caller still owns the entire unpublished table.
    unsafe { table.write_bytes(0xff, 1) };
    table.cast()
}

pub(crate) fn resolved(path: *const c_char) -> u64 {
    check_path(path);
    record("media");
    crate::MEDIA
}
