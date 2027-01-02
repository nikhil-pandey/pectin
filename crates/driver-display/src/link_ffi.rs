// SPDX-License-Identifier: MIT
//! Synchronous link synthesis ABI declared by native/link_policy.hpp.
#![allow(unsafe_code, reason = "C linkage and borrowed native images")]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::ddc;
use crate::link::apertures::Mapper;
use crate::link::clocks::{self, Peer};
use crate::link::completion::{self, ModeSetResult, Waits};
use crate::link::drive::{Engine, Output, Port, Target, Values};
use crate::link::selection::Setup;
use crate::link::sink::State;
use crate::link::{
    self, AviImage, Axis, Channel, Plan, Plane, PlaneRequest, Raster, Rates, Request, Storage,
};
use crate::link::{phy, pipeline};
use crate::modes::Timing;
use pectin_kernel_io_pages::IoPages;
use pectin_platform_mailbox_channel::Channel as Mailbox;

#[repr(C)]
pub struct Window {
    region: *mut c_void,
    base: u64,
    bytes: u32,
}

#[repr(C)]
pub struct Apertures {
    shared: [Window; 3],
    ports: [[Window; 7]; 2],
    valid: unsafe extern "C" fn(*const c_void) -> bool,
    map: unsafe extern "C" fn(*mut c_void, &IoPages, u32) -> bool,
    chip_id: unsafe extern "C" fn() -> u32,
}

impl Mapper for Apertures {
    type Window = Window;

    fn shared(&self) -> &[Window; 3] {
        &self.shared
    }

    fn ports(&self) -> &[[Window; 7]; 2] {
        &self.ports
    }

    fn valid(&self, window: &Window) -> bool {
        // SAFETY: The native adapter retains each mapping object for boot.
        unsafe { (self.valid)(window.region) }
    }

    fn map(&self, window: &Window) -> bool {
        let pages = IoPages::covering(window.base, window.bytes as usize, 16383);
        // SAFETY: The lock protects the empty mapping. Each checked physical
        // interval belongs to the corresponding native register bank.
        unsafe { (self.map)(window.region, &pages, window.bytes) }
    }

    fn chip_id(&self) -> u32 {
        // SAFETY: The caller just validated HVS before reading register zero.
        unsafe { (self.chip_id)() }
    }
}

#[repr(C)]
pub struct Phy {
    phy: *const c_void,
    rate: *const c_void,
    hdmi: *const c_void,
    dvp: *const c_void,
    valve: *const c_void,
    csc: *const c_void,
    video: *const c_void,
    packet: *const c_void,
    hvs: *const c_void,
    controller: *const c_void,
    valid: unsafe extern "C" fn(*const c_void) -> bool,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
    read: unsafe extern "C" fn(*const c_void, u32, &mut u32) -> bool,
    delay_us: extern "C" fn(u32),
    sleep_ms: extern "C" fn(u32),
    unconfirmed_hdr: extern "C" fn(u32),
    dsb_sy: extern "C" fn(),
    ddc_base: u64,
    ddc: *mut c_void,
    map_ddc: unsafe extern "C" fn(u32, &IoPages, *mut c_void) -> bool,
    now_usec: extern "C" fn() -> u64,
    report: unsafe extern "C" fn(u32, &Timing, u8, &ModeSetResult, bool, bool),
}

const _: () = {
    assert!(link::Rate::Invalid as u32 == 0 && link::Rate::Ordinary as u32 == 1);
    assert!(link::Rate::High as u32 == 2);
    assert!(size_of::<Window>() == 24 && align_of::<Window>() == 8);
    assert!(
        offset_of!(Window, region) == 0
            && offset_of!(Window, base) == 8
            && offset_of!(Window, bytes) == 16
    );
    assert!(size_of::<Apertures>() == 432 && align_of::<Apertures>() == 8);
    assert!(offset_of!(Apertures, shared) == 0 && offset_of!(Apertures, ports) == 72);
    assert!(offset_of!(Apertures, valid) == 408 && offset_of!(Apertures, map) == 416);
    assert!(offset_of!(Apertures, chip_id) == 424);
    assert!(offset_of!(Engine, ready) == 18);
    assert!(size_of::<Phy>() == 176 && align_of::<Phy>() == 8);
    assert!(offset_of!(Phy, phy) == 0 && offset_of!(Phy, rate) == 8);
    assert!(offset_of!(Phy, hdmi) == 16 && offset_of!(Phy, dvp) == 24);
    assert!(offset_of!(Phy, valve) == 32 && offset_of!(Phy, csc) == 40);
    assert!(offset_of!(Phy, video) == 48 && offset_of!(Phy, packet) == 56);
    assert!(offset_of!(Phy, hvs) == 64 && offset_of!(Phy, controller) == 72);
    assert!(offset_of!(Phy, valid) == 80);
    assert!(offset_of!(Phy, write) == 88 && offset_of!(Phy, read) == 96);
    assert!(offset_of!(Phy, delay_us) == 104 && offset_of!(Phy, sleep_ms) == 112);
    assert!(offset_of!(Phy, unconfirmed_hdr) == 120 && offset_of!(Phy, dsb_sy) == 128);
    assert!(offset_of!(Phy, ddc_base) == 136 && offset_of!(Phy, ddc) == 144);
    assert!(offset_of!(Phy, map_ddc) == 152 && offset_of!(Phy, now_usec) == 160);
    assert!(size_of::<Setup>() == 1 && align_of::<Setup>() == 1);
    assert!(size_of::<ModeSetResult>() == 52 && align_of::<ModeSetResult>() == 4);
    assert!(offset_of!(ModeSetResult, ok) == 0 && offset_of!(ModeSetResult, hvs_d0) == 1);
    assert!(offset_of!(ModeSetResult, waits) == 2 && offset_of!(ModeSetResult, vco_div) == 4);
    assert!(offset_of!(ModeSetResult, rm_offset) == 8 && offset_of!(ModeSetResult, pclk_hz) == 12);
    assert!(
        offset_of!(ModeSetResult, hvs_ctrl0) == 16 && offset_of!(ModeSetResult, hvs_primary) == 20
    );
    assert!(size_of::<Waits>() == 2 && align_of::<Waits>() == 1);
    assert!(offset_of!(Waits, checked) == 0 && offset_of!(Waits, expired) == 1);
    assert!(offset_of!(Phy, report) == 168);
    assert!(size_of::<Port>() == 8 && align_of::<Port>() == 4);
    assert!(
        offset_of!(Port, rate) == 0
            && offset_of!(Port, sink) == 4
            && offset_of!(Port, firmware) == 7
    );
    assert!(size_of::<Engine>() == 20 && align_of::<Engine>() == 4);
    assert!(
        offset_of!(Engine, ports) == 0
            && offset_of!(Engine, setup) == 16
            && offset_of!(Engine, chip) == 17
    );
    assert!(size_of::<Output<Phy>>() == 32 && align_of::<Output<Phy>>() == 8);
    assert!(offset_of!(Output<Phy>, io) == 0 && offset_of!(Output<Phy>, target) == 8);
    assert!(offset_of!(Output<Phy>, values) == 16 && offset_of!(Output<Phy>, result) == 24);
    assert!(size_of::<Target>() == 56 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, timing) == 0 && offset_of!(Target, address) == 32);
    assert!(offset_of!(Target, stride) == 40 && offset_of!(Target, slot) == 44);
    assert!(offset_of!(Target, hdmi) == 48 && offset_of!(Target, scdc) == 49);
    assert!(size_of::<Values>() == 176 && align_of::<Values>() == 8);
    assert!(offset_of!(Values, image) == 0 && offset_of!(Values, frame) == 36);
    assert!(offset_of!(Values, plan) == 72 && offset_of!(Values, plane) == 120);
    assert!(offset_of!(Values, slot) == 164 && offset_of!(Values, high) == 168);
    assert!(size_of::<State>() == 3 && align_of::<State>() == 1);
    assert!(offset_of!(State, clear) == 1 && offset_of!(State, completed) == 2);
    assert!(size_of::<Axis>() == 8 && align_of::<Axis>() == 2);
    assert!(
        offset_of!(Axis, blanking) == 2
            && offset_of!(Axis, front) == 4
            && offset_of!(Axis, sync) == 6
    );
    assert!(size_of::<Request>() == 24 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, v) == 8 && offset_of!(Request, hpositive) == 16);
    assert!(offset_of!(Request, vpositive) == 17 && offset_of!(Request, hz) == 20);
    assert!(size_of::<Raster>() == 36 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, y2alt) == 16 && offset_of!(Raster, counts) == 20);
    assert!(size_of::<AviImage>() == 36 && align_of::<AviImage>() == 4);
    assert!(size_of::<Plan>() == 48 && align_of::<Plan>() == 8);
    assert!(offset_of!(Plan, divider) == 8 && offset_of!(Plan, nominal) == 16);
    assert!(offset_of!(Plan, count) == 24 && offset_of!(Plan, divider_word) == 28);
    assert!(
        offset_of!(Plan, count_word) == 32
            && offset_of!(Plan, word_mode) == 36
            && offset_of!(Plan, profile) == 40
    );
    assert!(size_of::<Channel>() == 24 && align_of::<Channel>() == 4);
    assert!(offset_of!(Channel, head) == 8 && offset_of!(Channel, active) == 20);
    assert!(size_of::<PlaneRequest>() == 32 && align_of::<PlaneRequest>() == 8);
    assert!(offset_of!(PlaneRequest, width) == 8 && offset_of!(PlaneRequest, height) == 12);
    assert!(offset_of!(PlaneRequest, stride) == 16 && offset_of!(PlaneRequest, context) == 20);
    assert!(
        offset_of!(PlaneRequest, port) == 24
            && offset_of!(PlaneRequest, later) == 28
            && offset_of!(PlaneRequest, ten_bits) == 29
    );
    assert!(
        size_of::<Plane>() == 44 && align_of::<Plane>() == 4 && offset_of!(Plane, control) == 40
    );
    assert!(size_of::<Storage>() == 24 && align_of::<Storage>() == 8);
    assert!(
        offset_of!(Storage, stride) == 8
            && offset_of!(Storage, slot) == 12
            && offset_of!(Storage, height) == 16
    );
    assert!(size_of::<Rates>() == 12 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, second) == 4 && offset_of!(Rates, third) == 8);
    assert!(size_of::<Peer>() == 1 && align_of::<Peer>() == 1);
    assert!(Peer::Untracked as u8 == 0 && Peer::Native as u8 == 1);
    assert!(Peer::Firmware as u8 == 2 && Peer::Paired as u8 == 3);
};

impl phy::Bus for Phy {
    fn write_phy(&self, offset: u32, value: u32) {
        // SAFETY: The locked transmitter owns the mapped PHY. The fixed
        // program checks every aligned offset against the aperture at build time.
        unsafe { (self.write)(self.phy, offset, value) }
    }

    fn write_rate(&self, offset: u32, value: u32) {
        // SAFETY: Only startup writes the checked rate-manager word.
        unsafe { (self.write)(self.rate, offset, value) }
    }

    fn read_phy(&self, offset: u32) -> Option<u32> {
        let mut word = 0;
        // SAFETY: The adapter checks mapping validity before the pulse read
        // and writes only this local word before returning synchronously.
        unsafe { (self.read)(self.phy, offset, &mut word) }.then_some(word)
    }

    fn delay_us(&self, us: u32) {
        (self.delay_us)(us)
    }

    fn sleep_ms(&self, ms: u32) {
        (self.sleep_ms)(ms)
    }
}

struct Region<'a, const BYTES: u32> {
    io: &'a Phy,
    bank: *const c_void,
}

impl<const BYTES: u32> pipeline::Region for Region<'_, BYTES> {
    const BYTES: u32 = BYTES;

    fn valid(&self) -> bool {
        // SAFETY: The mapping object is borrowed throughout the locked call.
        unsafe { (self.io.valid)(self.bank) }
    }

    fn read(&self, offset: u32) -> Option<u32> {
        if !offset.is_multiple_of(4) || offset >= BYTES {
            return None;
        }
        let mut word = 0;
        // SAFETY: Each aperture spans BYTES whole, aligned bytes in multiples
        // of four. The adapter checks validity before reading one register.
        unsafe { (self.io.read)(self.bank, offset, &mut word) }.then_some(word)
    }

    fn write(&self, offset: u32, value: u32) {
        if offset.is_multiple_of(4) && offset < BYTES {
            // SAFETY: The mode setter owns this live, word-aligned window
            // exclusively. Stores follow the stage's validity check.
            unsafe { (self.io.write)(self.bank, offset, value) }
        }
    }
}

// The native adapter copies the controller into private scratch on each
// successful map. No Rust reference ever borrows the shared EDID cache.
struct Ddc<'a>(&'a Phy);

impl ddc::Bus for Ddc<'_> {
    fn read(&self, offset: u32) -> u32 {
        let mut word = 0;
        // SAFETY: Only DDC control and status are read here. Both are aligned
        // words inside the current, live 0x58-byte window.
        unsafe { (self.0.read)(self.0.ddc, offset, &mut word) };
        word
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The SCDC write program uses only aligned register offsets
        // from 0 through 0x50, within the same controller snapshot.
        unsafe { (self.0.write)(self.0.ddc, offset, value) }
    }

    fn now(&self) -> u64 {
        (self.0.now_usec)()
    }

    fn delay(&self, us: u32) {
        (self.0.delay_us)(us)
    }
}

impl completion::Bus for Phy {
    fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool {
        let pages = IoPages::covering(self.ddc_base, 0x58, 16383);
        // SAFETY: port_io lends disjoint scratch and the base for this port.
        // Each attempt copies the mapping before the first controller access.
        if !unsafe { (self.map_ddc)(port, &pages, self.ddc) } {
            return false;
        }
        ddc::write(&Ddc(self), offset, value, None)
    }

    fn hdmi(&self) -> impl pipeline::Region {
        Region::<0x300> {
            io: self,
            bank: self.hdmi,
        }
    }

    fn dvp(&self) -> impl pipeline::Region {
        Region::<0x200> {
            io: self,
            bank: self.dvp,
        }
    }

    fn valve(&self) -> impl pipeline::Region {
        Region::<0x100> {
            io: self,
            bank: self.valve,
        }
    }

    fn csc(&self) -> impl pipeline::Region {
        Region::<0x80> {
            io: self,
            bank: self.csc,
        }
    }

    fn video(&self) -> impl pipeline::Region {
        Region::<0x100> {
            io: self,
            bank: self.video,
        }
    }

    fn hvs(&self) -> impl pipeline::Region {
        Region::<0x1a000> {
            io: self,
            bank: self.hvs,
        }
    }

    fn controller(&self) -> impl pipeline::Region {
        Region::<0x10> {
            io: self,
            bank: self.controller,
        }
    }

    fn dsb_sy(&self) {
        (self.dsb_sy)()
    }

    fn packet(&self) -> impl pipeline::Region {
        Region::<0x200> {
            io: self,
            bank: self.packet,
        }
    }

    fn separate_packet_bank(&self) -> bool {
        self.hdmi != self.packet
    }

    fn unconfirmed_hdr(&self, port: u32) {
        (self.unconfirmed_hdr)(port)
    }

    fn report(
        &self,
        port: u32,
        timing: &Timing,
        chip: u8,
        out: &ModeSetResult,
        high: bool,
        acknowledged: bool,
    ) {
        // SAFETY: The native logger reads these initialized snapshots
        // synchronously and retains neither pointer.
        unsafe { (self.report)(port, timing, chip, out, high, acknowledged) }
    }
}

/// # Safety
/// Supply the exclusive initialized engine and immutable register table for
/// this boot. Hold the HDMI lock through all synchronous, non-throwing calls.
/// Pass an immutable port number or null to acquire only shared windows.
// SAFETY: The native adapter retains the region objects and all callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_acquire(
    engine: &mut Engine,
    io: &Apertures,
    port: Option<&u32>,
) -> bool {
    match port {
        None => engine.supported(io),
        Some(&port) => engine.request(io, port),
    }
}

/// # Safety
/// Hold the HDMI lock and lend the initialized engine exclusively. Keep the
/// selected port mapped with its own DDC scratch and non-reentrant callbacks.
// SAFETY: The native session supplies only a ready port under the HDMI lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_stop(engine: &mut Engine, io: &Phy, port: u32) -> bool {
    engine.stop(io, port)
}

/// # Safety
/// Hold the HDMI lock. Lend the initialized engine, results and DDC scratch
/// exclusively and each prepared image and target immutably. The two lists
/// must be inactive and disjoint from each other and any live display list.
/// Supply the validated clocks, port mappings and unlocked mailbox channel.
/// All callbacks must be synchronous, non-reentrant and non-unwinding.
// SAFETY: The native session retains each stack image through this call.
// A null second port selects an already admitted single-port request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_drive(
    engine: &mut Engine,
    primary: u32,
    mailbox: &Mailbox,
    plan: Rates,
    first: &mut Output<'_, Phy>,
    second: Option<&mut Output<'_, Phy>>,
) -> bool {
    engine.drive(primary, mailbox, plan, first, second)
}

// SAFETY: output_signal.hpp supplies the frequency by value and compares the high-rate code.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_classify(hz: u64) -> u32 {
    link::classify(hz) as u32
}

// SAFETY: receiver_gate.hpp supplies a decoded clock and SCDC flag by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_permits(hz: u32, limit_millions: u32, scdc: bool) -> bool {
    link::permits(hz, limit_millions, scdc)
}

/// # Safety
/// Supply exclusive writable storage for a single Plan until return.
// SAFETY: board_clock.hpp lends a stack result. An empty plan has a zero divider.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_make_plan(hz: u32, out: &mut MaybeUninit<Plan>) {
    out.write(link::make_plan(hz).unwrap_or_default());
}

/// # Safety
/// Supply an initialized immutable request and disjoint exclusive writable
/// storage for the image. Both must stay live until return.
// SAFETY: board_timing.hpp passes separate records. The base is a numeric device address.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_raster(
    request: &Request,
    address: u64,
    stride: u32,
    out: &mut MaybeUninit<Raster>,
) -> bool {
    let Some(image) = link::raster(request, address, stride) else {
        return false;
    };
    out.write(image);
    true
}

/// # Safety
/// Supply exclusive storage for nine aligned words for this call.
// SAFETY: output_signal.hpp passes a complete AVI image as a single output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_avi(
    width: u16,
    height: u16,
    vic: u8,
    hdr: bool,
    out: &mut MaybeUninit<AviImage>,
) -> bool {
    let Some(image) = link::metadata(width, height, vic, hdr) else {
        return false;
    };
    out.write(image);
    true
}

/// # Safety
/// Supply exclusive writable storage for one Channel for this call.
// SAFETY: hvs_layout.hpp supplies a local output and passes scalar indices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_channel(
    later: bool,
    index: u32,
    out: &mut MaybeUninit<Channel>,
) {
    out.write(link::channel(later, index));
}

/// # Safety
/// Supply a live, initialized request and exclusive writable storage for a
/// separate plane image for this call.
// SAFETY: board_planes.hpp lends its request and caller-owned output synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_plane(
    input: &PlaneRequest,
    out: &mut MaybeUninit<Plane>,
) -> bool {
    let Some(image) = link::plane(input) else {
        return false;
    };
    out.write(image);
    true
}

// SAFETY: display_session.hpp supplies numeric addresses and sizes by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_storage_fits(input: Storage) -> bool {
    input.fits()
}

// SAFETY: These by-value address ranges are never dereferenced.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_separate(a: Storage, b: Storage) -> bool {
    link::separate(a, b)
}

/// # Safety
/// Supply the board's live synchronous property channel with the HDMI lock
/// held and the mailbox lock free. Callbacks must not reenter or unwind.
// SAFETY: display_session.hpp borrows the static board channel. A zero
// first rate denotes rejection and cannot be a prepared M2MC request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_prepare_clocks(
    mailbox: &Mailbox,
    target: u32,
    peer: Peer,
    peer_hz: u32,
) -> Rates {
    clocks::prepare(mailbox, target, peer, peer_hz).unwrap_or_default()
}
