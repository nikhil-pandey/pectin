// SPDX-License-Identifier: MIT
//! Synchronous link synthesis ABI declared by native/link_policy.hpp.
#![allow(unsafe_code, reason = "C linkage and borrowed native images")]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::ddc;
use crate::link::clocks::{self, Peer};
use crate::link::completion::{self, ModeSetResult, Start, Waits};
use crate::link::selection::{self, Setup};
use crate::link::sink::State;
use crate::link::{
    self, AviImage, Axis, Channel, Plan, Plane, PlaneRequest, Raster, Rates, Request, Storage,
};
use crate::link::{phy, pipeline};
use pectin_kernel_io_pages::IoPages;
use pectin_platform_mailbox_channel::Channel as Mailbox;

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
}

const _: () = {
    assert!(link::Rate::Invalid as u32 == 0 && link::Rate::Ordinary as u32 == 1);
    assert!(link::Rate::High as u32 == 2);
    assert!(size_of::<Phy>() == 168 && align_of::<Phy>() == 8);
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
    assert!(size_of::<Start>() == 48 && align_of::<Start>() == 8);
    assert!(offset_of!(Start, plan) == 0 && offset_of!(Start, image) == 8);
    assert!(offset_of!(Start, frame) == 16 && offset_of!(Start, output) == 24);
    assert!(offset_of!(Start, hdmi) == 32 && offset_of!(Start, hpositive) == 33);
    assert!(offset_of!(Start, vpositive) == 34 && offset_of!(Start, hdr_peak) == 35);
    assert!(offset_of!(Start, high) == 36 && offset_of!(Start, acknowledged) == 37);
    assert!(offset_of!(Start, link_hz) == 40);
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
}

/// # Safety
/// Hold the HDMI lock and supply the live mapped port. The display list
/// must be inactive and disjoint from every active list. Lend the immutable
/// plane, exclusive setup byte (zero on first use) and exclusive output prefix
/// for the call. All callbacks must be synchronous and non-reentrant.
// SAFETY: output_engine.hpp owns the locked scaler and its initialized state.
// No native callback retains the image or the result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_select_plane(
    io: &Phy,
    port: u32,
    later: bool,
    setup: &mut Setup,
    slot: u32,
    plane: &Plane,
    prefix: &mut [u32; 8],
) -> bool {
    selection::select(io, port, later, setup, slot, plane, prefix)
}

/// # Safety
/// Hold the HDMI lock across this call. Supply all mapped regions for the
/// selected port with the lengths checked in the mode setter.
/// Lend the plan, raster and packet immutably and the initialized result
/// exclusively. Provide the exclusive sink state and private DDC mapping
/// scratch for this port. Keep all storage disjoint from mapped regions.
/// All callbacks must be synchronous, non-reentrant and non-unwinding.
// SAFETY: hdmi_kms_bcm2712.cpp owns the regions and lends the stack images
// until return. The native callbacks never retain Rust storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_phy(
    io: &Phy,
    port: u32,
    later: bool,
    sink: &mut State,
    start: Option<&mut Start<'_>>,
) -> bool {
    completion::program(io, port, later, sink, start)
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

/// # Safety
/// Keep the same channel and HDMI lock as during preparation. Supply that
/// plan after stopping the affected outputs. Callbacks must not unwind.
// SAFETY: display_session.hpp owns the reservation and serializes all writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_apply_clocks(mailbox: &Mailbox, plan: Rates) -> bool {
    clocks::apply(mailbox, plan)
}
