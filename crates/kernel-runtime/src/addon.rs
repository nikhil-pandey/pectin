//! Installed add-on slot and native scanout table from kernel/runtime/addon_slot.h.
#![allow(
    unsafe_code,
    reason = "Boot-lifetime add-on table and installed ARM64 entry"
)]

use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;

use crate::startup;

#[cfg(not(target_os = "none"))]
#[path = "startup_host/addon.rs"]
mod screen;

#[cfg(target_os = "none")]
mod screen {
    use super::{Scanout, c_void};

    // SAFETY: The linked display methods take the indicated primitive
    // arguments and the exact addon_scanout layout checked below.
    unsafe extern "C" {
        #[link_name = "kpi_OSKext_sKextLock"]
        pub(super) static mut KEXT_LOCK: *mut c_void;
        #[link_name = "_ZN6pectin7display10addon_viewER13addon_scanout"]
        pub(super) fn view(output: *mut Scanout) -> bool;
        #[link_name = "_ZN6pectin7display12addon_targetEmR13addon_scanout"]
        pub(super) fn target(owner: usize, output: *mut Scanout) -> u32;
        #[link_name = "_ZN6pectin7display12scanout_flipEmjPj"]
        pub(super) fn flip(owner: usize, index: u32, frame: *mut u32) -> u32;
        #[link_name = "_ZN6pectin7display15scanout_releaseEm"]
        pub(super) fn release_entry(owner: usize);
        #[link_name = "_ZN6pectin7display13addon_monitorEPKh"]
        pub(super) fn monitor_entry(edid: *const u8);
    }
}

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
    release: unsafe extern "C" fn(usize),
    monitor: unsafe extern "C" fn(*const u8),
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

#[repr(C)]
struct Slot {
    magic: [u8; 16],
    bytes: u32,
    entry: u32,
    reserved: [u32; 2],
}

const _: () = {
    assert!(size_of::<Slot>() == 32 && offset_of!(Slot, entry) == 20);
};

// SAFETY: The installer owns the executable slot. The host reads only the
// entry offset in the stable header and never assumes its initial value.
unsafe extern "C" {
    static pectin_addon_slot: Slot;
}

// SAFETY: The table is immutable. Its pointers name a permanent C string
// and XNU's lock slot, which Rust never dereferences or modifies.
unsafe impl Sync for Host {}

static HOST: Host = Host {
    bytes: size_of::<Host>() as u32,
    reserved: 0,
    name: c"pectin".as_ptr(),
    kext_lock: &raw const screen::KEXT_LOCK,
    view: view_entry,
    target: target_entry,
    flip: flip_entry,
    release: screen::release_entry,
    monitor: screen::monitor_entry,
};

unsafe fn view(output: *mut Scanout) -> i32 {
    // SAFETY: The add-on lends a complete, writable scanout record.
    i32::from(unsafe { screen::view(output) })
}

unsafe fn target(owner: usize, output: *mut Scanout) -> i32 {
    // SAFETY: The add-on supplies an owner and exclusive scanout storage.
    let status = unsafe { screen::target(owner, output) };
    // Darwin IOReturn values from darwin_abi.hpp.
    startup::scanout_target(
        status,
        0,
        0xe000_02d8u32 as i32,
        0xe000_02d5u32 as i32,
        0xe000_02bcu32 as i32,
    )
}

fn flip(owner: usize, index: u32) -> i32 {
    // SAFETY: The display accepts the caller's nonzero owner and a null
    // optional frame pointer. Zero owners never reach the native method.
    i32::from(
        owner != 0 && startup::scanout_flip(unsafe { screen::flip(owner, index, ptr::null_mut()) }),
    )
}

unsafe extern "C" fn view_entry(output: *mut Scanout) -> i32 {
    // SAFETY: addon_slot.h requires a writable output from the add-on.
    unsafe { view(output) }
}

unsafe extern "C" fn target_entry(owner: usize, output: *mut Scanout) -> i32 {
    // SAFETY: The same output loan lasts throughout the synchronous call.
    unsafe { target(owner, output) }
}

extern "C" fn flip_entry(owner: usize, index: u32) -> i32 {
    flip(owner, index)
}

pub(super) unsafe fn start() {
    let slot = &raw const pectin_addon_slot;
    // SAFETY: The installer fills this aligned header before startup. A
    // nonzero entry points to ARM64 code with addon_entry_t's signature.
    unsafe {
        let entry = (&raw const (*slot).entry).read_volatile();
        if entry != 0 {
            let address = slot.cast::<u8>().wrapping_add(entry as usize);
            let run: unsafe extern "C" fn(&Host) = core::mem::transmute(address);
            run(&HOST);
        }
    }
}
