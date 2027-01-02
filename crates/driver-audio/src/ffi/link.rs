// SPDX-License-Identifier: MIT
//! Native register mappings from hdmi_audio_bcm2712.cpp.

use crate::link::dma::{self, Fault, Start};
use crate::link::packet::Slot;
use crate::link::session::{Acquire, Session, Stop};
use crate::link::{Bank, Link, Playback, Probe, Register, Registers, Running};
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
    packet: *const c_void,
    dma: *const c_void,
    clock: *const c_void,
    generation: extern "C" fn() -> u32,
    valid: unsafe extern "C" fn(*const c_void) -> bool,
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
    sleep_ms: extern "C" fn(u32),
    delay_us: extern "C" fn(u32),
    restore_timeout: extern "C" fn(u32),
    mai_busy: extern "C" fn(u32),
}

const _: () = {
    assert!(size_of::<LinkIo>() == 120 && align_of::<LinkIo>() == 8);
    assert!(offset_of!(LinkIo, hdmi) == 0 && offset_of!(LinkIo, mai) == 8);
    assert!(offset_of!(LinkIo, phy) == 16 && offset_of!(LinkIo, rate) == 24);
    assert!(offset_of!(LinkIo, packet) == 32 && offset_of!(LinkIo, dma) == 40);
    assert!(offset_of!(LinkIo, clock) == 48 && offset_of!(LinkIo, generation) == 56);
    assert!(offset_of!(LinkIo, valid) == 64 && offset_of!(LinkIo, read) == 72);
    assert!(offset_of!(LinkIo, write) == 80 && offset_of!(LinkIo, sleep_ms) == 88);
    assert!(offset_of!(LinkIo, delay_us) == 96 && offset_of!(LinkIo, restore_timeout) == 104);
    assert!(offset_of!(LinkIo, mai_busy) == 112);
    assert!(size_of::<Fault>() == 12 && align_of::<Fault>() == 4);
    assert!(offset_of!(Fault, cs) == 0 && offset_of!(Fault, cb) == 4);
    assert!(offset_of!(Fault, debug) == 8);
    assert!(size_of::<Start>() == 4);
    assert!(size_of::<Running>() == 16 && align_of::<Running>() == 4);
    assert!(offset_of!(Running, state) == 0 && offset_of!(Running, rm) == 4);
    assert!(offset_of!(Running, vco) == 8 && offset_of!(Running, gate_mask) == 12);
    assert!(size_of::<Acquire>() == 4 && size_of::<Stop>() == 4);
    assert!(size_of::<Session>() == 88 && align_of::<Session>() == 4);
    assert!(offset_of!(Session, slot) == 0 && offset_of!(Session, owned) == 84);
    assert!(offset_of!(Session, ungated) == 85 && offset_of!(Session, dma_stuck) == 86);
    assert!(size_of::<Slot>() == 84 && align_of::<Slot>() == 4);
    assert!(offset_of!(Slot, loan) == 0 && offset_of!(Slot, quiesced) == 80);
    assert!(offset_of!(Slot, enable_only) == 81 && offset_of!(Slot, armed) == 82);
    assert!(size_of::<Probe>() == 40 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, hotplug) == 0 && offset_of!(Probe, scheduler) == 4);
    assert!(offset_of!(Probe, config) == 8 && offset_of!(Probe, mode) == 12);
};

impl LinkIo {
    fn region(&self, bank: Bank) -> *const c_void {
        match bank {
            Bank::Hdmi => self.hdmi,
            Bank::Mai => self.mai,
            Bank::Phy => self.phy,
            Bank::Rate => self.rate,
            Bank::Packet => self.packet,
            Bank::Dma => self.dma,
            Bank::Clock => self.clock,
        }
    }
}

impl Registers for LinkIo {
    fn generation(&self) -> u32 {
        (self.generation)()
    }

    fn valid(&self, bank: Bank) -> bool {
        // SAFETY: Each bank refers to a live native region object, including
        // when that region does not currently have a valid mapping.
        unsafe { (self.valid)(self.region(bank)) }
    }

    fn read(&self, register: Register) -> u32 {
        let (bank, offset) = register.address();
        // SAFETY: The adapter retains its mapping and supplies rd32 with DMB LD.
        // Register construction checks word alignment and the bank's bounds.
        unsafe { (self.read)(self.region(bank), offset) }
    }

    fn write(&self, register: Register, value: u32) {
        let (bank, offset) = register.address();
        // SAFETY: The driver holds the display lock and owns the mapping.
        // wr32 brackets the bounded word store with DMB ST and DSB SY.
        unsafe { (self.write)(self.region(bank), offset, value) };
    }

    fn sleep_ms(&self, ms: u32) {
        (self.sleep_ms)(ms)
    }

    fn delay_us(&self, us: u32) {
        (self.delay_us)(us)
    }

    fn restore_timeout(&self, sample: u32) {
        (self.restore_timeout)(sample)
    }

    fn mai_busy(&self, control: u32) {
        (self.mai_busy)(control)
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
/// Retain the DMA10 mapping and callbacks, and exclusively lend an initialized
/// fault record for a diagnostic probe or pass null for a quiet probe.
// SAFETY: prepare and start retain the channel until the read completes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_dma_idle(io: &LinkIo, report: Option<&mut Fault>) -> bool {
    dma::idle(io, report)
}

/// # Safety
/// Keep the active channel mapped and supply its pinned physical base.
// SAFETY: The timer reads DMA10 synchronously and treats UINT32_MAX as failure.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_dma_frame(io: &LinkIo, base: u64) -> u32 {
    dma::frame(io, &super::RING, base).unwrap_or(u32::MAX)
}

/// # Safety
/// Exclusively lend the initialized session under the display lock. Keep all
/// mappings live. No callback may access the session until this call returns.
// SAFETY: The caller supplies the previous stream's clock and generation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_begin(
    io: &LinkIo,
    previous: Running,
    session: &mut Session,
) -> bool {
    Playback::new(io, previous).begin(session)
}

/// # Safety
/// Exclusively lend the initialized session under the display lock, retaining
/// all mappings and callbacks. Callbacks must leave the session untouched.
// SAFETY: The owner has already resolved the previous loan.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_acquire(
    io: &LinkIo,
    running: Running,
    session: &mut Session,
) -> Acquire {
    Playback::new(io, running).acquire(session)
}

/// # Safety
/// Hold the display lock, keep the initialized plan readable, the banks mapped
/// and the described ring pinned. Lend the initialized slot and fault record
/// exclusively throughout this operation, including in all callbacks.
// SAFETY: The caller owns the suspended slot and has published the descriptor.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_start_dma(
    io: &LinkIo,
    running: Running,
    slot: &mut Slot,
    plan: &Plan,
    physical: u64,
    config: u32,
    report: &mut Fault,
) -> Start {
    Playback::new(io, running).start(slot, plan, physical, config, report)
}

/// # Safety
/// Exclusively lend the initialized session under the display lock. Keep all
/// mappings live and exclude callback access to the borrowed session.
// SAFETY: The owner retains the pinned buffer even after a failed reset.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_stop(
    io: &LinkIo,
    running: Running,
    session: &mut Session,
    config: u32,
    transport: bool,
) -> Stop {
    Playback::new(io, running).stop(session, config, transport)
}
