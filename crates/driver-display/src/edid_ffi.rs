// SPDX-License-Identifier: MIT
//! EDID and SCDC access from platform/bcm2712/vc_mailbox.cpp and
//! native/edid.hpp at 89c628d3, with the cache from vc_mailbox.cpp at fc81d365.
#![allow(unsafe_code, reason = "Boot caches, device registers and C linkage")]

use crate::ddc::discovery::{self, Extensions, Failure, Record};
use crate::ddc::{self, Bus, Reply};
use crate::hdr::{self, Sink};
use crate::kpi;
use crate::modes::edid::EdidMode;
use crate::modes::firmware;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use pectin_kernel_io_pages::IoPages;
use pectin_kernel_iokit::Mapping;
use pectin_platform_mailbox_channel::Channel;

const _: () = {
    assert!(size_of::<Reply>() == 1 && align_of::<Reply>() == 1);
    assert!(Reply::NoAnswer as u8 == 0 && Reply::Edid as u8 == 1);
    assert!(Reply::NotEdid as u8 == 2 && Reply::Unavailable as u8 == 3);
    assert!(size_of::<Record>() == 256 && size_of::<Extensions>() == 256);
    assert!(size_of::<Failure>() == 28 && align_of::<Failure>() == 4);
    assert!(offset_of!(Failure, control) == 0 && offset_of!(Failure, format) == 4);
    assert!(offset_of!(Failure, enable) == 8 && offset_of!(Failure, status) == 12);
    assert!(offset_of!(Failure, header) == 16 && offset_of!(Failure, read) == 24);
    assert!(offset_of!(Failure, changed) == 25);
    assert!(size_of::<Sink>() == 7 && align_of::<Sink>() == 1);
    assert!(offset_of!(Sink, peak) == 4 && offset_of!(Sink, darkest) == 6);
};

// One permanent page mapping for each port. A probe can overlap a mode
// change (P133). Publish a single address, and let each operation build its
// own view. Even racing successful mappings remain live for the entire boot.
static MAPPED: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static FULL: [AtomicPtr<u8>; 2] = [const { AtomicPtr::new(ptr::null_mut()) }; 2];

struct Controller {
    mapping: Mapping,
}

fn controller(port: u32, pages: &IoPages) -> Option<Controller> {
    let cached = MAPPED.get(port as usize)?;
    let mut mapped = cached.load(Ordering::Acquire);
    if mapped == 0 {
        if pages.length == 0 {
            return None;
        }
        // SAFETY: Both callers supply the checked page range for this port.
        mapped = unsafe { kpi::kpi_ml_io_map(pages.start, pages.length) };
        if mapped == 0 {
            return None;
        }
        cached.store(mapped, Ordering::Release);
    }
    let mut mapping = Mapping::default();
    mapping.install(mapped, pages.displacement, ddc::WINDOW);
    Some(Controller { mapping })
}

fn select(port: u32) -> Option<Controller> {
    controller(port, &ddc::pages(port)?)
}

pub(crate) fn scdc_write(port: u32, offset: u8, value: u8) -> bool {
    ddc::scdc(port, offset, value, |pages| controller(port, pages))
}

impl Bus for Controller {
    fn read(&self, register: u32) -> u32 {
        // SAFETY: DDC reads aligned control, status and response registers
        // at offsets 0x28 through 0x50 in the live 0x58-byte window.
        unsafe { self.mapping.read32(register as usize) }
    }
    fn write(&self, register: u32, value: u32) {
        // SAFETY: All offsets select aligned device registers up through
        // 0x50. These lie outside Rust allocations. EDID and SCDC have
        // distinct snapshots but may share the physical controller (P133).
        unsafe { self.mapping.write_shared_device32(register as usize, value) }
    }
    fn now(&self) -> u64 {
        kpi::now_us()
    }
    fn delay(&self, us: u32) {
        pectin_kernel_iokit::delay_us(us)
    }
}

// SAFETY: The boot display path and then the single hot-plug worker
// publish a record only after discovery, before the next write to this port.
// The native reader copies exactly the initialized blocks into OSData.
#[unsafe(no_mangle)]
extern "C" fn pectin_display_full_edid(port: u32) -> *const u8 {
    FULL.get(port as usize)
        .map_or(ptr::null(), |slot| slot.load(Ordering::Acquire))
}

unsafe fn cache(port: u32, base: &[u8; 128], extension: &[u8; 128]) -> *mut Extensions {
    let Some(slot) = FULL.get(port as usize) else {
        return ptr::null_mut();
    };
    let mut full = slot.load(Ordering::Acquire);
    // SAFETY: Registration and the single hot-plug worker are successive
    // exclusive owners of these four blocks. Both inputs are separate
    // initialized records. Preserve the first pair even if a later read fails.
    unsafe {
        if full.is_null() {
            full = kpi::kpi_IOMallocData(512).cast();
            if full.is_null() {
                return ptr::null_mut();
            }
            slot.store(full, Ordering::Release);
        }
        for (offset, &byte) in base.iter().chain(extension).enumerate() {
            // Keep the byte copy out of the freestanding memcpy that uses x18.
            full.add(offset).write_volatile(byte);
        }
        full.add(256).cast()
    }
}

/// # Safety
/// Supply disjoint writable reply and status
/// storage for one synchronous presence probe.
// SAFETY: The controller mapping stays live throughout the probe.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_read_ddc(
    port: u32,
    out: Option<&mut [MaybeUninit<u8>; 32]>,
    mut last: Option<&mut MaybeUninit<u32>>,
) -> Reply {
    if let Some(status) = last.as_deref_mut() {
        status.write(0);
    }
    let Some(out) = out else {
        return Reply::Unavailable;
    };
    out.fill(MaybeUninit::new(0));
    let Some(bus) = select(port) else {
        return Reply::Unavailable;
    };
    ddc::probe(&bus, 0, None, Some(out), last)
}

// SAFETY: The brightness code and nit count are integers.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_nits(code: u8) -> u32 {
    hdr::nits(code)
}

// Boot and hot-plug orchestration from vc_mailbox.cpp and
// display_bcm2712.cpp at e31de0ac.
#[repr(u32)]
enum Source {
    None = 0,
    Ddc = 1,
    Mailbox = 2,
}

#[repr(C)]
struct BootEdid {
    port: u32,
    attempts: u32,
    source: Source,
}

const _: () = {
    assert!(size_of::<BootEdid>() == 12 && align_of::<BootEdid>() == 4);
    assert!(offset_of!(BootEdid, port) == 0 && offset_of!(BootEdid, attempts) == 4);
    assert!(offset_of!(BootEdid, source) == 8);
};

fn discover(
    mask: u32,
    output: &mut MaybeUninit<Record>,
    length: &mut u32,
    port: &mut u32,
    attempts: Option<&mut u32>,
    mode: &mut MaybeUninit<EdidMode>,
) -> bool {
    *length = 0;
    // SAFETY: Zero initializes all 256 bytes. Building the nested array
    // separately emits a freestanding memcpy that clobbers XNU's x18.
    let output = unsafe {
        output.as_mut_ptr().write_bytes(0, 1);
        output.assume_init_mut()
    };
    // Select both requested controllers before starting the elapsed timer.
    let first = if mask & 1 != 0 { select(0) } else { None };
    let second = if mask & 2 != 0 { select(1) } else { None };
    let found = discovery::discover(
        [first.as_ref(), second.as_ref()],
        &kpi::Diagnostics,
        output,
        attempts,
        |index, bytes| {
            *length = bytes;
            *port = index;
        },
    );
    found
        && parse(
            *port,
            &output[0],
            (*length >= 256).then_some(&output[1]),
            *length,
            mode,
        )
}

fn parse(
    port: u32,
    base: &[u8; 128],
    extension: Option<&[u8; 128]>,
    length: u32,
    output: &mut MaybeUninit<EdidMode>,
) -> bool {
    // SAFETY: The native caller provides a full exclusive mode record.
    // All fields are integers, booleans or aggregates of them. Zero the
    // padding too, just as the native parser did before checking length.
    let mode = unsafe {
        output.as_mut_ptr().write_bytes(0, 1);
        output.assume_init_mut()
    };
    if length < 128 {
        return false;
    }
    mode.parse(base, extension, |mode, extension, count| {
        // An invalid port or unavailable controller skips just the extra
        // reads. The original parser still finishes the first two blocks.
        let Some(bus) = select(port) else { return };
        // SAFETY: Selection validated the port. The owner copies both
        // blocks and returns a disjoint 256-byte cache tail or null. The
        // tail may be uninitialized and retains partial reads on failure.
        let Some(cache) = (unsafe { cache(port, base, extension).as_mut() }) else {
            return;
        };
        discovery::more(&bus, count, cache, mode, |index, kind, status| {
            kpi::block(port, index, kind, status);
        });
    })
}

/// # Safety
/// Supply the unlocked mailbox channel and separate
/// writable output records. The connector is -1 (unknown), 0 or 1.
// SAFETY: Registration runs before the hot-plug worker and owns the caches.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_boot_edid(
    channel: &Channel,
    connector: i32,
    output: &mut MaybeUninit<Record>,
    length: &mut u32,
    mode: &mut MaybeUninit<EdidMode>,
) -> BootEdid {
    let mut result = BootEdid {
        port: u32::from(connector == 1),
        attempts: 0,
        source: Source::None,
    };
    let mask = if connector < 0 { 3 } else { 1 << result.port };
    if discover(
        mask,
        output,
        length,
        &mut result.port,
        Some(&mut result.attempts),
        mode,
    ) {
        result.source = Source::Ddc;
        return result;
    }

    // A failed EDID exchange leaves all bytes and the DDC length intact.
    // SAFETY: The record starts with a 128-byte base block. The mailbox
    // initializes that entire block on success and never touches the tail.
    let block = unsafe { &mut *output.as_mut_ptr().cast::<[MaybeUninit<u8>; 128]>() };
    if firmware::edid(channel, Some(block)) {
        // SAFETY: The complete base was just published on success.
        let base = unsafe { &*output.as_ptr().cast::<[u8; 128]>() };
        if parse(u32::MAX, base, None, 128, mode) {
            *length = 128;
            result.source = Source::Mailbox;
        }
    }
    result
}

/// # Safety
/// Lend disjoint outputs and exclusive use of this port's full EDID cache.
/// A stand-in supplies an already initialized first block and length 128.
// SAFETY: Registration and the single hot-plug worker retain all records and
// the mapping cache through synchronous reads and waits.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_discover(
    port: u32,
    output: Option<&mut MaybeUninit<Record>>,
    length: Option<&mut u32>,
    mode: &mut MaybeUninit<EdidMode>,
    stand_in: bool,
) -> bool {
    let (Some(output), Some(length)) = (output, length) else {
        return false;
    };
    if stand_in {
        // SAFETY: The caller copied only the add-on's initialized first
        // block. Never borrow the other 128 bytes of this stack record.
        let base = unsafe { &*output.as_ptr().cast::<[u8; 128]>() };
        return parse(port, base, None, *length, mode);
    }
    if port >= 2 {
        return false;
    }
    let mut selected = port;
    discover(1 << port, output, length, &mut selected, None, mode)
}
