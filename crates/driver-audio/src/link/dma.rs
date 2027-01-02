// SPDX-License-Identifier: MIT
//! DMA10 startup and shutdown from drivers/audio/{stream_transaction.hpp,
//! hdmi_audio_bcm2712.cpp} at 948ecf00. Register fields from dma4_channel.hpp.
#![forbid(unsafe_code)]

use super::diagnostics;
use super::packet::Slot;
use super::{Bank, Link, Playback, Poll, Register, Registers, Running, Wait};
use crate::stream::{self, Plan, Route};
use crate::transport::{self, Dma, MAX_BYTES, Progress, Ring};

// DMA4 channel selection from drivers/audio/{hdmi_dma_route,dma_window}.hpp
// at ebfacc23. The firmware mask and the mapping must use the same channel.
#[derive(Default)]
#[repr(C)]
pub struct Window {
    pub address: u64,
    pub size: u32,
    pub channel: u32,
}

const fn channel_window(
    base: u64,
    size: u64,
    first: u32,
    stride: u32,
    channel: u32,
    mask: u32,
) -> Window {
    // A complete slot and a checked controller end bound both the
    // multiplication and the addition below.
    assert!(channel < 32 && mask & (1 << channel) != 0 && channel >= first);
    assert!(stride > 0 && size > 0 && base.checked_add(size).is_some());
    let slot = (channel - first) as u64;
    assert!(slot < size / stride as u64);
    Window {
        address: base + slot * stride as u64,
        size: stride,
        channel,
    }
}

const DMA10: Window = channel_window(0x10_0001_0600, 0x600, 6, 0x100, 10, 0x7c0);
// Original slot fixture and driver assertions.
const _: () = assert!(DMA10.address == 0x10_0001_0a00 && DMA10.size == 0x100);

pub fn window(state: u32) -> Window {
    if super::notifications::ready(state) {
        DMA10
    } else {
        Window::default()
    }
}

pub struct Setup {
    pub revision: u32,
    pub request: u32,
    pub fifo: u64,
}

// Only a freshly allocated, idle buffer may be released on failure. A
// successful boot pin belongs to the driver even after a failed DMA reset.
pub struct Pinned<Describe, Release> {
    pub physical: u64,
    pub describe: Describe,
    pub release: Release,
}

// prepare at 7530025f. Check the live link and idle channel before pinning
// the ring. Register the interrupt before choosing the descriptor's IRQ bit.
pub fn prepare<Describe: FnOnce(Dma) -> bool, Release: FnOnce()>(
    io: &impl Registers,
    route: &mut Route,
    setup: Setup,
    pin: impl FnOnce(usize, usize) -> Option<Pinned<Describe, Release>>,
    setup_irq: impl FnOnce() -> bool,
    barrier: impl FnOnce(),
) -> bool {
    let link = Link {
        io,
        state: io.generation(),
    };
    if !link.prepare() {
        return false;
    }
    const DESCRIPTOR_BYTES: usize = size_of::<[u32; 8]>();
    const _: () = assert!(MAX_BYTES.is_multiple_of(32) && DESCRIPTOR_BYTES == 32);
    let Some(ring) = pin(MAX_BYTES + DESCRIPTOR_BYTES, 16384) else {
        return false;
    };
    let interrupt = setup_irq();
    // Preserve the firmware policy bits separately from the five-bit
    // request. Commit the configuration only after the system barrier.
    let port = io.port();
    let firmware = setup.request & 31;
    let selected = stream::dma_route(port, setup.revision, setup.request);
    if selected.dreq != firmware {
        diagnostics::override_request(io, port, firmware, selected.dreq);
    }
    route.dreq = selected.dreq;
    let dma = Dma {
        physical: ring.physical,
        fifo: setup.fifo,
        request: selected.dreq,
        interrupt,
    };
    if !(ring.describe)(dma) {
        (ring.release)();
        return false;
    }
    barrier();
    route.config = selected.config;
    true
}

pub(crate) const CS: Register = Register::new(Bank::Dma, 0);
const CB: Register = Register::new(Bank::Dma, 0x04);
const DEBUG: Register = Register::new(Bank::Dma, 0x0c);
const TRANSFER: Register = Register::new(Bank::Dma, 0x10);
const SOURCE: Register = Register::new(Bank::Dma, 0x14);
const SOURCE_INFO: Register = Register::new(Bank::Dma, 0x18);
const LENGTH: Register = Register::new(Bank::Dma, 0x24);
const NEXT: Register = Register::new(Bank::Dma, 0x28);
const ACTIVE: u32 = 1;
const ERROR: u32 = 1 << 10;
const OUTSTANDING: u32 = 1 << 25;
const RESET: u32 = 1 << 23;
const PROTECTION: u32 = 3 << 8;
const _: () = assert!(PROTECTION == 0x300);

#[derive(Default)]
pub struct Fault {
    pub cs: u32,
    pub cb: u32,
    pub debug: u32,
}

pub enum Start {
    Active,
    Cancelled,
    BeforeMai,
    BeforeDma,
    Timeout,
    Sink,
    Inactive,
    Busy,
    PacketsDisabled,
    Unavailable,
    Clock,
    LinkChanged,
    Blocked,
}

pub fn idle(io: &impl Registers, report: Option<&mut Fault>) -> bool {
    let cb = io.read(CB);
    if cb != 0 && report.is_none() {
        return false;
    }
    let cs = io.read(CS);
    if cb == 0 && cs & (ACTIVE | OUTSTANDING | ERROR) == 0 {
        return true;
    }
    if let Some(report) = report {
        *report = Fault {
            cs,
            cb,
            debug: io.read(DEBUG),
        };
    }
    false
}

impl<R: Registers> Playback<'_, R> {
    // The owner has already taken the packet and primed the ring. It logs
    // the result, rechecks the generation on success and rolls back on error.
    pub(super) fn start(
        &self,
        slot: &mut Slot,
        plan: &Plan,
        physical: u64,
        config: u32,
        report: &mut Fault,
    ) -> Start {
        let link = &self.link;
        if !link.current() {
            return Start::Cancelled;
        }
        if !self.connected() {
            return Start::BeforeMai;
        }
        if !link.current()
            || !link.program(plan)
            || !link.current()
            || !self.enable_packet(slot, &plan.info)
            || !link.current()
        {
            return Start::Cancelled;
        }
        if !self.connected() {
            return Start::BeforeDma;
        }
        if !link.current() {
            return Start::Cancelled;
        }
        link.io
            .write(CB, (physical.wrapping_add(MAX_BYTES as u64) >> 5) as u32);
        if !link.current() {
            return Start::Cancelled;
        }
        link.io.write(CS, config | ACTIVE);
        if !link.current() {
            return Start::Cancelled;
        }
        match Wait::Activation(link.state).bits(link.io, CS, ERROR | ACTIVE, ACTIVE) {
            Poll::Exhausted(cs) => {
                let cb = link.io.read(CB);
                let debug = link.io.read(DEBUG);
                *report = Fault { cs, cb, debug };
                Start::Timeout
            }
            Poll::Matched if link.current() => Start::Active,
            _ => Start::Cancelled,
        }
    }
}

pub fn stop(io: &impl Registers, config: u32, stuck: &mut bool) {
    // An empty first descriptor still needs an independent idle check.
    if io.read(CB) != 0 || !idle(io, None) {
        io.write(CS, config);
        Wait::Shutdown.bits(io, CS, OUTSTANDING, 0);
        io.write(CS, PROTECTION);
        let debug = io.read(DEBUG);
        io.write(DEBUG, debug | RESET);
        let cleared = Wait::Shutdown.bits(io, CB, u32::MAX, 0);
        *stuck = !matches!(cleared, Poll::Matched) || !idle(io, None);
    }
}

pub fn frame(io: &impl Registers, ring: &Ring, base: u64) -> Option<u32> {
    if io.read(CS) & (ACTIVE | ERROR) != ACTIVE {
        return None;
    }
    let source = io.read(SOURCE);
    let info = io.read(SOURCE_INFO);
    ring.position(source, info, base)
}

// timer_tick at 5e5ade2b probes presence on the latest generation, then
// compares the clock against the generation captured at stream startup.
pub fn poll(
    io: &impl Registers,
    ring: &Ring,
    running: impl FnOnce() -> Running,
    base: &u64,
    timing: impl FnOnce() -> (u32, u32),
) -> Progress {
    let current = Link {
        io,
        state: io.generation(),
    };
    let present = current.active() && {
        let stream = running();
        Link {
            io,
            state: stream.state,
        }
        .clock_matches(stream.rm, stream.vco)
    };
    let position = if present {
        frame(io, ring, *base)
    } else {
        None
    };
    let (previous, hz) = timing();
    transport::progress(present, previous, position, hz)
}

// From dma10_irq_handler at 946fdc6f. Write one in the interrupt field and
// zero in the error field. The native handler timestamps after the store.
#[cfg(target_os = "none")]
pub fn acknowledge(io: &impl Registers) -> bool {
    const INTERRUPT: u32 = 1 << 2;
    let cs = io.read(CS);
    if cs & INTERRUPT == 0 {
        return false;
    }
    io.write(CS, (cs & !ERROR) | INTERRUPT);
    true
}

// log_transport_state at 946fdc6f always captures the whole DMA channel.
// Only the subsequent MAI snapshot belongs to the running link.
pub fn diagnostics(
    io: &impl Registers,
    active: bool,
    running: impl Fn() -> u32,
    channel: &mut [u32; 8],
) -> Option<[u32; 5]> {
    *channel = [
        io.read(CS),
        io.read(CB),
        io.read(DEBUG),
        io.read(TRANSFER),
        io.read(SOURCE),
        io.read(SOURCE_INFO),
        io.read(LENGTH),
        io.read(NEXT),
    ];
    let stream = || Link {
        io,
        state: running(),
    };
    if !active || !stream().active() {
        return None;
    }
    stream().fault()
}
