//! Empty and installed Mach-O add-on slots from the native startup probe.
#![allow(
    unsafe_code,
    reason = "executable Mach-O slot and add-on host callbacks"
)]

use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::{native, record};

macro_rules! slot {
    ($entry:literal) => {
        // SAFETY: Match kernel/runtime/addon_slot.h. The slot is page aligned
        // in executable memory. Its only possible entry is the ARM64 branch
        // immediately after the 32-byte header, with the host pointer in x0.
        std::arch::global_asm!(concat!(
            ".text\n.globl _pectin_addon_slot\n.p2align 12\n_pectin_addon_slot:\n",
            ".ascii \"PI5 ADDON SLOT 1\"\n.long 0x10000, ",
            $entry,
            ", 0, 0\n",
            "1: b _addon_entry\n"
        ));
    };
}

#[cfg(feature = "filled_slot")]
slot!("1f - _pectin_addon_slot");
#[cfg(not(feature = "filled_slot"))]
slot!("0");

#[derive(Default)]
#[repr(C)]
struct Scanout {
    phys: u64,
    width: u32,
    height: u32,
    pitch: u32,
    flip: u32,
    cursor: u64,
    cursor_x: i32,
    cursor_y: i32,
    cursor_w: u32,
    cursor_h: u32,
    cursor_pitch: u32,
    reserved: u32,
    swap: u64,
}

#[repr(C)]
struct Host {
    bytes: u32,
    reserved: u32,
    name: *const c_char,
    kext_lock: *const *mut c_void,
    view: unsafe extern "C" fn(*mut Scanout) -> i32,
    target: unsafe extern "C" fn(usize, *mut Scanout) -> i32,
    flip: unsafe extern "C" fn(usize, u32) -> i32,
    release: extern "C" fn(usize),
    monitor: extern "C" fn(*const u8),
}

const _: () = {
    assert!(size_of::<Host>() == 64 && align_of::<Host>() == 8);
    assert!(offset_of!(Host, bytes) == 0 && offset_of!(Host, name) == 8);
    assert!(offset_of!(Host, kext_lock) == 16 && offset_of!(Host, view) == 24);
    assert!(offset_of!(Host, target) == 32 && offset_of!(Host, flip) == 40);
    assert!(offset_of!(Host, release) == 48 && offset_of!(Host, monitor) == 56);
    assert!(size_of::<Scanout>() == 64 && align_of::<Scanout>() == 8);
    assert!(offset_of!(Scanout, width) == 8 && offset_of!(Scanout, flip) == 20);
};

static RELEASED: AtomicUsize = AtomicUsize::new(0);
static MONITOR: AtomicPtr<u8> = AtomicPtr::new(ptr::null_mut());

// SAFETY: The display API takes an exclusive output for this call.
#[unsafe(export_name = "_ZN6pectin7display10addon_viewER13addon_scanout")]
extern "C" fn view(output: &mut Scanout) -> bool {
    output.width = 1920;
    true
}

// SAFETY: The fixture supplies owners one through four and a writable
// record. The display enum's four values are checked in startup_policy.hpp.
#[unsafe(export_name = "_ZN6pectin7display12addon_targetEmR13addon_scanout")]
extern "C" fn target(owner: usize, output: &mut Scanout) -> u32 {
    output.flip = 1;
    [0, 1, 3, 2][owner - 1]
}

// SAFETY: Return kOk or kBadState without borrowing the optional output.
#[unsafe(export_name = "_ZN6pectin7display12scanout_flipEmjPj")]
extern "C" fn flip(_: usize, index: u32, _: *mut u32) -> u32 {
    if index != 0 { 0 } else { 3 }
}

fn release(owner: usize) {
    RELEASED.store(owner, Ordering::Relaxed);
}

fn monitor(edid: *const u8) {
    MONITOR.store(edid.cast_mut(), Ordering::Relaxed);
}

// SAFETY: The host publishes these native display symbols by address.
#[unsafe(export_name = "_ZN6pectin7display15scanout_releaseEm")]
extern "C" fn release_entry(owner: usize) {
    release(owner);
}

// SAFETY: The test records only the EDID address, never its contents.
#[unsafe(export_name = "_ZN6pectin7display13addon_monitorEPKh")]
extern "C" fn monitor_entry(edid: *const u8) {
    monitor(edid);
}

// SAFETY: The populated slot branches here from the native entry point
// with its immutable, boot-lifetime host table.
#[unsafe(no_mangle)]
unsafe extern "C" fn addon_entry(host: &Host) {
    assert_eq!(host.bytes as usize, size_of::<Host>());
    // SAFETY: The host name is a permanent C literal.
    assert_eq!(unsafe { CStr::from_ptr(host.name) }, c"pectin");
    assert_eq!(host.kext_lock, &raw const native::KEXT_LOCK);
    let mut screen = Scanout::default();
    // SAFETY: The driver supplies its actual three native adapters. Each
    // output loan ends before the next one and the owner numbers select
    // the four independent result cases.
    unsafe {
        assert_eq!((host.view)(&mut screen), 1);
        assert_eq!(screen.width, 1920);
        assert_eq!((host.target)(1, &mut screen), 0);
        assert_eq!(screen.flip, 1);
        assert_eq!((host.target)(2, &mut screen), 0xe000_02d8u32 as i32);
        assert_eq!((host.target)(3, &mut screen), 0xe000_02d5u32 as i32);
        assert_eq!((host.target)(4, &mut screen), 0xe000_02bcu32 as i32);
        assert_eq!((host.flip)(1, 1), 1);
        assert_eq!((host.flip)(1, 0), 0);
        assert_eq!((host.flip)(0, 1), 0);
    }

    // These two fields point straight to service doubles. Check each
    // address supplied by C++ and exercise the Rust implementations directly.
    assert!(ptr::fn_addr_eq(
        host.release,
        release_entry as extern "C" fn(usize)
    ));
    release(1);
    assert_eq!(RELEASED.load(Ordering::Relaxed), 1);
    static EDID: [u8; 128] = [0; 128];
    assert!(ptr::fn_addr_eq(
        host.monitor,
        monitor_entry as extern "C" fn(*const u8)
    ));
    monitor(EDID.as_ptr());
    assert_eq!(MONITOR.load(Ordering::Relaxed).cast_const(), EDID.as_ptr());
    record("add-on");
}
