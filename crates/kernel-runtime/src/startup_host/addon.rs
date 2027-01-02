//! Empty and installed Mach-O add-on slots from the native startup probe.
#![allow(
    unsafe_code,
    reason = "executable Mach-O slot and add-on host callbacks"
)]

use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use super::{Host, Scanout};
pub(super) use crate::native::KEXT_LOCK;
use crate::record;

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

static RELEASED: AtomicUsize = AtomicUsize::new(0);
static MONITOR: AtomicPtr<u8> = AtomicPtr::new(ptr::null_mut());

pub(super) unsafe fn view(output: *mut Scanout) -> bool {
    // SAFETY: The add-on lends a writable scanout for this call.
    unsafe { (*output).width = 1920 };
    true
}

pub(super) unsafe fn target(owner: usize, output: *mut Scanout) -> u32 {
    // SAFETY: The fixture supplies owners one through four and a writable record.
    unsafe { (*output).flip = 1 };
    [0, 1, 3, 2][owner - 1]
}

pub(super) unsafe fn flip(_: usize, index: u32, _: *mut u32) -> u32 {
    if index != 0 { 0 } else { 3 }
}

fn release(owner: usize) {
    RELEASED.store(owner, Ordering::Relaxed);
}

fn monitor(edid: *const u8) {
    MONITOR.store(edid.cast_mut(), Ordering::Relaxed);
}

pub(super) extern "C" fn release_entry(owner: usize) {
    release(owner);
}

pub(super) extern "C" fn monitor_entry(edid: *const u8) {
    monitor(edid);
}

// SAFETY: The populated slot branches here from the native entry point
// with its immutable, boot-lifetime host table.
#[unsafe(no_mangle)]
unsafe extern "C" fn addon_entry(host: &Host) {
    assert_eq!(host.bytes as usize, size_of::<Host>());
    // SAFETY: The host name is a permanent C literal.
    assert_eq!(unsafe { CStr::from_ptr(host.name) }, c"pectin");
    assert_eq!(host.kext_lock, &raw const KEXT_LOCK);
    let mut screen = Scanout::default();
    // Check every installed address, then use the same Rust implementation
    // as each ABI entry without calling Rust through C linkage.
    assert!(ptr::fn_addr_eq(
        host.view,
        super::view_entry as unsafe extern "C" fn(*mut Scanout) -> i32
    ));
    assert!(ptr::fn_addr_eq(
        host.target,
        super::target_entry as unsafe extern "C" fn(usize, *mut Scanout) -> i32
    ));
    assert!(ptr::fn_addr_eq(
        host.flip,
        super::flip_entry as extern "C" fn(usize, u32) -> i32
    ));
    // SAFETY: Each output loan ends before the next one. The four owner
    // numbers select the independent result cases.
    unsafe {
        assert_eq!(super::view(&mut screen), 1);
        assert_eq!(screen.width, 1920);
        assert_eq!(super::target(1, &mut screen), 0);
        assert_eq!(screen.flip, 1);
        assert_eq!(super::target(2, &mut screen), 0xe000_02d8u32 as i32);
        assert_eq!(super::target(3, &mut screen), 0xe000_02d5u32 as i32);
        assert_eq!(super::target(4, &mut screen), 0xe000_02bcu32 as i32);
    }
    assert_eq!(super::flip(1, 1), 1);
    assert_eq!(super::flip(1, 0), 0);
    assert_eq!(super::flip(0, 1), 0);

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
