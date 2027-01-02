// SPDX-License-Identifier: MIT
//! EDID and SCDC access from platform/bcm2712/vc_mailbox.cpp and
//! native/edid.hpp at 89c628d3. Use one controller snapshot per operation.
#![allow(unsafe_code, reason = "Native cache, device registers and C linkage")]

use crate::ddc::discovery::{self, Extensions, Failure, Record};
use crate::ddc::{self, Bus, Reply};
use crate::hdr::{self, Sink};
use crate::modes::edid::EdidMode;
use crate::modes::firmware;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_kernel_io_pages::IoPages;
use pectin_kernel_iokit::Mapping;
use pectin_platform_mailbox_channel::Channel;

#[repr(C)]
pub(crate) struct Ddc {
    snapshot: unsafe extern "C" fn(u32, &IoPages, &mut Mapping) -> bool,
    now: extern "C" fn() -> u64,
    pub(crate) delay: extern "C" fn(u32),
    pub(crate) sleep: extern "C" fn(u32),
    unstable: extern "C" fn(u32, u32, bool),
    recovered: extern "C" fn(u32, u32, u32, u32, u64),
    failed: extern "C" fn(u32, u32, u32, u64, &Failure),
    cache: unsafe extern "C" fn(u32, &[u8; 128], &[u8; 128]) -> *mut Extensions,
    report: extern "C" fn(u32, u32, u8, u32),
}

const _: () = {
    assert!(size_of::<Reply>() == 1 && align_of::<Reply>() == 1);
    assert!(Reply::NoAnswer as u8 == 0 && Reply::Edid as u8 == 1);
    assert!(Reply::NotEdid as u8 == 2 && Reply::Unavailable as u8 == 3);
    assert!(size_of::<Ddc>() == 72 && align_of::<Ddc>() == 8);
    assert!(offset_of!(Ddc, snapshot) == 0 && offset_of!(Ddc, now) == 8);
    assert!(offset_of!(Ddc, delay) == 16 && offset_of!(Ddc, sleep) == 24);
    assert!(offset_of!(Ddc, unstable) == 32 && offset_of!(Ddc, recovered) == 40);
    assert!(offset_of!(Ddc, failed) == 48 && offset_of!(Ddc, cache) == 56);
    assert!(offset_of!(Ddc, report) == 64);
    assert!(size_of::<Record>() == 256 && size_of::<Extensions>() == 256);
    assert!(size_of::<Failure>() == 28 && align_of::<Failure>() == 4);
    assert!(offset_of!(Failure, control) == 0 && offset_of!(Failure, format) == 4);
    assert!(offset_of!(Failure, enable) == 8 && offset_of!(Failure, status) == 12);
    assert!(offset_of!(Failure, header) == 16 && offset_of!(Failure, read) == 24);
    assert!(offset_of!(Failure, changed) == 25);
    assert!(size_of::<Sink>() == 7 && align_of::<Sink>() == 1);
    assert!(offset_of!(Sink, peak) == 4 && offset_of!(Sink, darkest) == 6);
};

struct Controller<'a> {
    io: &'a Ddc,
    mapping: Mapping,
}

impl Ddc {
    fn controller(&self, port: u32, pages: &IoPages) -> Option<Controller<'_>> {
        let mut mapping = Mapping::default();
        // SAFETY: Both callers selected a real port and its 0x58-byte bank.
        // The native cache copies a boot-lifetime mapping on success. It
        // retains neither pointer and is never borrowed by Rust.
        let ok = unsafe { (self.snapshot)(port, pages, &mut mapping) };
        ok.then_some(Controller { io: self, mapping })
    }

    fn select(&self, port: u32) -> Option<Controller<'_>> {
        self.controller(port, &ddc::pages(port)?)
    }

    pub(crate) fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool {
        ddc::scdc(port, offset, value, |pages| self.controller(port, pages))
    }
}

impl Bus for Controller<'_> {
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
        (self.io.now)()
    }
    fn delay(&self, us: u32) {
        (self.io.delay)(us)
    }
}

impl discovery::Effects for Ddc {
    fn sleep(&self, ms: u32) {
        (self.sleep)(ms);
    }
    fn unstable(&self, port: u32, attempt: u32, changed: bool) {
        (self.unstable)(port, attempt, changed);
    }
    fn recovered(&self, port: u32, attempt: u32, limit: u32, length: u32, ms: u64) {
        (self.recovered)(port, attempt, limit, length, ms);
    }
    fn failed(&self, port: u32, attempts: u32, limit: u32, ms: u64, failure: &Failure) {
        (self.failed)(port, attempts, limit, ms, failure);
    }
}

/// # Safety
/// Supply the board's DDC table and disjoint writable reply and status
/// storage for one synchronous presence probe.
// SAFETY: The mailbox retains the controller mapping throughout the probe.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_read_ddc(
    io: &Ddc,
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
    let Some(bus) = io.select(port) else {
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
    io: &Ddc,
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
    let first = if mask & 1 != 0 { io.select(0) } else { None };
    let second = if mask & 2 != 0 { io.select(1) } else { None };
    let found = discovery::discover(
        [first.as_ref(), second.as_ref()],
        io,
        output,
        attempts,
        |index, bytes| {
            *length = bytes;
            *port = index;
        },
    );
    found
        && parse(
            io,
            *port,
            &output[0],
            (*length >= 256).then_some(&output[1]),
            *length,
            mode,
        )
}

fn parse(
    io: &Ddc,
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
        let Some(bus) = io.select(port) else { return };
        // SAFETY: Selection validated the port. The owner copies both
        // blocks and returns a disjoint 256-byte cache tail or null. The
        // tail may be uninitialized and retains partial reads on failure.
        let Some(cache) = (unsafe { (io.cache)(port, base, extension).as_mut() }) else {
            return;
        };
        discovery::more(&bus, count, cache, mode, |index, kind, status| {
            (io.report)(port, index, kind, status);
        });
    })
}

/// # Safety
/// Supply the board DDC table, its unlocked mailbox channel and separate
/// writable output records. The connector is -1 (unknown), 0 or 1.
// SAFETY: Registration runs before the hot-plug worker and owns the caches.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_boot_edid(
    io: &Ddc,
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
        io,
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
        if parse(io, u32::MAX, base, None, 128, mode) {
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
// the native mapping cache through synchronous reads and waits.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_discover(
    io: &Ddc,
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
        return parse(io, port, base, None, *length, mode);
    }
    if port >= 2 {
        return false;
    }
    let mut selected = port;
    discover(io, 1 << port, output, length, &mut selected, None, mode)
}
