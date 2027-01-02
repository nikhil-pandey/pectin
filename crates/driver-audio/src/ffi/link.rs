// SPDX-License-Identifier: MIT
//! Native register mappings from hdmi_audio_bcm2712.cpp.

use crate::link::{Bank, Link, Probe, Register, Registers};
use crate::sink::LpcmRates;
use crate::stream::Plan;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
struct LinkIo {
    hdmi: *const c_void,
    mai: *const c_void,
    phy: *const c_void,
    rate: *const c_void,
    current: extern "C" fn(u32) -> bool,
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
}

const _: () = {
    assert!(size_of::<LinkIo>() == 56 && align_of::<LinkIo>() == 8);
    assert!(offset_of!(LinkIo, hdmi) == 0 && offset_of!(LinkIo, mai) == 8);
    assert!(offset_of!(LinkIo, phy) == 16 && offset_of!(LinkIo, rate) == 24);
    assert!(offset_of!(LinkIo, current) == 32 && offset_of!(LinkIo, read) == 40);
    assert!(offset_of!(LinkIo, write) == 48);
    assert!(size_of::<Probe>() == 40 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, hotplug) == 0 && offset_of!(Probe, scheduler) == 4);
    assert!(offset_of!(Probe, config) == 8 && offset_of!(Probe, mode) == 12);
};

impl LinkIo {
    fn address(&self, register: Register) -> (*const c_void, u32) {
        let (bank, offset) = register.address();
        let region = match bank {
            Bank::Hdmi => self.hdmi,
            Bank::Mai => self.mai,
            Bank::Phy => self.phy,
            Bank::Rate => self.rate,
        };
        (region, offset)
    }
}

impl Registers for LinkIo {
    fn current(&self, state: u32) -> bool {
        (self.current)(state)
    }

    fn read(&self, register: Register) -> u32 {
        let (region, offset) = self.address(register);
        // SAFETY: The adapter retains its mapping and supplies rd32 with DMB LD.
        // Register construction checks word alignment and the bank's bounds.
        unsafe { (self.read)(region, offset) }
    }

    fn write(&self, register: Register, value: u32) {
        let (region, offset) = self.address(register);
        // SAFETY: The driver holds the display lock and validates both regions
        // before the sequence. wr32 brackets the word store with DMB ST and DSB SY.
        unsafe { (self.write)(region, offset, value) };
    }
}

/// # Safety
/// Keep the HDMI bank mapped and all synchronous callbacks live through return.
// SAFETY: The ready sink's current generation gates each status read.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_active(io: &LinkIo, state: u32) -> bool {
    Link { io, state }.active()
}

/// # Safety
/// Lend the active PHY and rate manager mappings for this stream.
// SAFETY: The driver supplies the running stream's captured clock values.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_clock(io: &LinkIo, state: u32, rm: u32, vco: u32) -> bool {
    Link { io, state }.clock_matches(rm, vco)
}

/// # Safety
/// Lend live link mappings and a separate writable output under the display
/// lock. Keep the current sink rates readable after the final generation check.
// SAFETY: offered_rates excludes display mode changes until this call returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_offered_rates(
    io: &LinkIo,
    state: u32,
    rates: *const LpcmRates,
    out: &mut MaybeUninit<LpcmRates>,
) -> bool {
    let Some(mode) = (Link { io, state }).mode() else {
        return false;
    };
    // SAFETY: The locked owner retains the rates for the confirmed generation.
    let sink = unsafe { &*rates };
    let offered = out.write(LpcmRates::default());
    // Whole-record copies reach a freestanding memcpy that uses XNU's x18.
    for (row, input) in offered.rates.iter_mut().zip(&sink.rates) {
        *row = *input;
    }
    mode.filter_rates(offered);
    true
}

/// # Safety
/// Lend the live HDMI, PHY and rate manager mappings under the display lock
/// and a disjoint output. Read the result only on success.
// SAFETY: start supplies a private probe and checks presence before using its mode.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_probe(
    io: &LinkIo,
    state: u32,
    out: &mut MaybeUninit<Probe>,
) -> bool {
    let Some(probe) = (Link { io, state }).probe() else {
        return false;
    };
    out.write(probe);
    true
}

/// # Safety
/// Keep the active stream's MAI and HDMI regions mapped and lend five
/// separate writable words. Only success initializes the output.
// SAFETY: Transport diagnostics use a private snapshot of the active link.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_fault(
    io: &LinkIo,
    state: u32,
    out: &mut MaybeUninit<[u32; 5]>,
) -> bool {
    let Some([control, thresholds, format, divider, status]) = (Link { io, state }).fault() else {
        return false;
    };
    out.write([control, thresholds, format, divider, status]);
    true
}

/// # Safety
/// Hold the display lock and lend the validated, writable MAI and HDMI banks.
/// The plan must stay immutable throughout the synchronous sequence.
// SAFETY: The caller owns the saved slot before programming the stream.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_program(io: &LinkIo, state: u32, plan: &Plan) -> bool {
    Link { io, state }.program(plan)
}

/// # Safety
/// Hold the display lock and lend the validated, writable MAI and HDMI banks.
// SAFETY: The caller has checked ownership and disabled the packet.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_quiesce(io: &LinkIo, state: u32) -> bool {
    Link { io, state }.quiesce()
}
