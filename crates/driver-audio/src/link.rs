// SPDX-License-Identifier: MIT
//! Guarded HDMI reads and MAI writes from drivers/audio/{generation_sample.hpp,
//! stream_transaction.hpp,hdmi_audio_bcm2712.cpp} and drivers/display/ordered_ops.hpp at b6ad2590.
#![forbid(unsafe_code)]

use crate::sink::LpcmRates;
use crate::stream::{Mode, Plan};

pub mod diagnostics;
pub mod dma;
pub mod notifications;
pub mod packet;
pub mod session;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bank {
    Hdmi,
    Mai,
    Phy,
    Rate,
    Packet,
    Dma,
    Clock,
}

impl Bank {
    const fn bytes(self) -> u32 {
        match self {
            Bank::Hdmi => 0x200,
            Bank::Mai => 0x14,
            Bank::Phy => 0x30,
            Bank::Rate => 0x1c,
            Bank::Packet => 0xb4,
            Bank::Dma => dma::DMA10.size,
            Bank::Clock => 0x0c,
        }
    }
}

// The native display resource table supplies the physical addresses.
// Keep the original order and first-failure behavior of prepare at e6bd98c5.
#[repr(C)]
pub struct Port {
    pub hdmi: u64,
    pub mai: u64,
    pub packet: u64,
    pub clock: u64,
    pub phy: u64,
    pub rate: u64,
    pub fifo: u64,
    pub clock_gate: u32,
}

impl Port {
    pub fn map(&self, mut install: impl FnMut(Bank, u64, usize) -> bool) -> bool {
        let mut map = |bank: Bank, address| install(bank, address, bank.bytes() as usize);
        map(Bank::Hdmi, self.hdmi)
            && map(Bank::Mai, self.mai)
            && map(Bank::Packet, self.packet)
            && map(Bank::Clock, self.clock)
            && map(Bank::Dma, dma::DMA10.address)
            && map(Bank::Phy, self.phy)
            && map(Bank::Rate, self.rate)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Register(Bank, u32);

impl Register {
    const fn new(bank: Bank, offset: u32) -> Self {
        assert!(offset.is_multiple_of(4) && offset <= bank.bytes() - 4);
        Self(bank, offset)
    }

    pub fn address(self) -> (Bank, u32) {
        (self.0, self.1)
    }
}

const HOTPLUG: Register = Register::new(Bank::Hdmi, 0x1c8);
const SCHEDULER: Register = Register::new(Bank::Hdmi, 0xe8);
const MODE_ACTIVE: u32 = 1 << 1;
const PACKET_CONFIG: Register = Register::new(Bank::Hdmi, 0xc4);
const PACKET_STATUS: Register = Register::new(Bank::Hdmi, 0xcc);
const RATE: Register = Register::new(Bank::Rate, 0x18);
const REFERENCE: Register = Register::new(Bank::Phy, 0x1c);
const POST: Register = Register::new(Bank::Phy, 0x28);
const VCO: Register = Register::new(Bank::Phy, 0x2c);
const HORIZONTAL_A: Register = Register::new(Bank::Hdmi, 0xec);
const HORIZONTAL_B: Register = Register::new(Bank::Hdmi, 0xf0);
const DEPTH: Register = Register::new(Bank::Hdmi, 0x18c);

const CONTROL: Register = Register::new(Bank::Mai, 0);
const THRESHOLDS: Register = Register::new(Bank::Mai, 0x04);
const FORMAT: Register = Register::new(Bank::Mai, 0x08);
const DIVIDER: Register = Register::new(Bank::Mai, 0x10);
const MAPPING: Register = Register::new(Bank::Hdmi, 0xa4);
const CONFIG: Register = Register::new(Bank::Hdmi, 0xa8);
const PACKET: Register = Register::new(Bank::Hdmi, 0xc0);
const RECOVERY: Register = Register::new(Bank::Hdmi, 0xd0);
const CTS0: Register = Register::new(Bank::Hdmi, 0xd4);
const CTS1: Register = Register::new(Bank::Hdmi, 0xd8);
// MAI fields from mai_positions.hpp (MIT). RESET, ERRORF, ERRORE, FLUSH, DLATE.
const RESET: u32 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 9) | (1 << 15);
const END_RECOVERY: u32 = 0x0200_0000;

pub trait Registers {
    fn generation(&self) -> u32;
    fn valid(&self, bank: Bank) -> bool;
    fn read(&self, register: Register) -> u32;
    fn write(&self, register: Register, value: u32);
    fn sleep_ms(&self, ms: u32);
    fn delay_us(&self, us: u32);
    fn port(&self) -> u32;
    fn log(&self, uart: bool, message: diagnostics::Message<'_>);
}

enum Poll {
    Matched,
    Exhausted(u32),
    Cancelled,
}

enum Wait {
    Packet(u32),
    Activation(u32),
    Shutdown,
}

impl Wait {
    // From drivers/display/bounded_sample.hpp and hdmi_audio_bcm2712.cpp
    // at 948ecf00. Shutdown must drain and reset even after sink loss.
    fn bits(&self, io: &impl Registers, register: Register, mask: u32, expected: u32) -> Poll {
        let current = || match *self {
            Self::Packet(state) | Self::Activation(state) => io.generation() == state,
            Self::Shutdown => true,
        };
        let mut result = Poll::Cancelled;
        for _ in 0..100 {
            if !current() {
                result = Poll::Cancelled;
                break;
            }
            let sample = io.read(register);
            if !current() {
                result = Poll::Cancelled;
                break;
            }
            if sample & mask == expected {
                result = Poll::Matched;
                break;
            }
            result = Poll::Exhausted(sample);
            match self {
                Self::Packet(_) => io.sleep_ms(1),
                Self::Activation(_) | Self::Shutdown => io.delay_us(10),
            }
        }
        // A final generation change overrides a match or the last delay.
        if current() { result } else { Poll::Cancelled }
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Running {
    pub state: u32,
    pub rm: u32,
    pub vco: u32,
    pub gate_mask: u32,
}

pub struct Playback<'a, R> {
    link: Link<'a, R>,
    rm: u32,
    vco: u32,
    gate_mask: u32,
}

impl<'a, R: Registers> Playback<'a, R> {
    pub fn new(io: &'a R, running: Running) -> Self {
        Self {
            link: Link {
                io,
                state: running.state,
            },
            rm: running.rm,
            vco: running.vco,
            gate_mask: running.gate_mask,
        }
    }

    fn connected(&self) -> bool {
        self.link.active() && self.link.clock_matches(self.rm, self.vco)
    }
}

pub struct Link<'a, R> {
    pub io: &'a R,
    pub state: u32,
}

#[repr(C)]
pub struct Probe {
    pub hotplug: u32,
    pub scheduler: u32,
    pub config: u32,
    pub mode: Mode,
}

impl<R: Registers> Link<'_, R> {
    fn current(&self) -> bool {
        self.io.generation() == self.state
    }

    // A failed predicate must suppress all subsequent reads and guards.
    pub fn active(&self) -> bool {
        notifications::ready(self.state)
            && self.current()
            && self.io.read(HOTPLUG) & 1 != 0
            && self.current()
            && self.io.read(SCHEDULER) & MODE_ACTIVE != 0
            && self.current()
    }

    // The initial channel and packet checks follow the link probe. Unlike
    // the startup snapshot, they do not check generation between words.
    pub fn prepare(&self) -> bool {
        self.active()
            && dma::idle(self.io, None)
            && self.io.read(PACKET_CONFIG) & packet::ENABLE != 0
    }

    pub fn clock_matches(&self, rm: u32, vco: u32) -> bool {
        self.current()
            && self.io.read(RATE) == rm
            && self.current()
            && self.io.read(VCO) == vco
            && self.current()
    }

    fn collect<const N: usize>(&self, registers: [Register; N]) -> Option<[u32; N]> {
        let mut words = [0; N];
        for (word, reg) in words.iter_mut().zip(registers) {
            if !self.current() {
                return None;
            }
            *word = self.io.read(reg);
        }
        self.current().then_some(words)
    }

    pub fn offered_rates(&self, sink: impl FnOnce() -> LpcmRates) -> Option<LpcmRates> {
        if !self.active() {
            return None;
        }
        let [rm, reference, post, vco, horizontal_a, horizontal_b, depth] = self.collect([
            RATE,
            REFERENCE,
            POST,
            VCO,
            HORIZONTAL_A,
            HORIZONTAL_B,
            DEPTH,
        ])?;
        let mode = Mode {
            rm,
            reference,
            post,
            vco,
            horizontal_a,
            horizontal_b,
            depth,
        };
        let mut rates = sink();
        mode.filter_rates(&mut rates);
        Some(rates)
    }

    // The start diagnostic needs both presence words even when HPD is low.
    // Keep a final generation check on each side of the two separate reads.
    fn probe(&self) -> Option<Probe> {
        let [hotplug, scheduler] = self.collect([HOTPLUG, SCHEDULER])?;
        if hotplug & 1 == 0 || scheduler & MODE_ACTIVE == 0 {
            return Some(Probe {
                hotplug,
                scheduler,
                config: 0,
                mode: Mode::default(),
            });
        }
        let [
            config,
            rm,
            reference,
            post,
            vco,
            horizontal_a,
            horizontal_b,
            depth,
        ] = self.collect([
            PACKET_CONFIG,
            RATE,
            REFERENCE,
            POST,
            VCO,
            HORIZONTAL_A,
            HORIZONTAL_B,
            DEPTH,
        ])?;
        Some(Probe {
            hotplug,
            scheduler,
            config,
            mode: Mode {
                rm,
                reference,
                post,
                vco,
                horizontal_a,
                horizontal_b,
                depth,
            },
        })
    }

    fn fault(&self) -> Option<[u32; 5]> {
        self.collect([CONTROL, THRESHOLDS, FORMAT, DIVIDER, PACKET_STATUS])
    }

    fn write_plan(&self, steps: &[(Register, u32)]) -> (usize, bool) {
        for (count, &(register, word)) in steps.iter().enumerate() {
            if !self.current() {
                return (count, false);
            }
            self.io.write(register, word);
        }
        (steps.len(), self.current())
    }

    fn program(&self, plan: &Plan) -> bool {
        if !self.io.valid(Bank::Mai) || !self.io.valid(Bank::Hdmi) {
            return false;
        }
        let words = &plan.words;
        let (_, complete) = self.write_plan(&[
            (DIVIDER, plan.divider),
            (CONTROL, RESET),
            (CONTROL, words.run),
            (FORMAT, plan.pcm),
            (THRESHOLDS, plan.thresholds),
            (CONFIG, words.config),
            (MAPPING, words.mapping),
            (PACKET, words.packet),
            (RECOVERY, words.recovery_n),
            (CTS0, words.cts),
            (CTS1, words.cts),
        ]);
        complete
    }

    fn quiesce(&self) -> bool {
        if !self.io.valid(Bank::Mai) || !self.io.valid(Bank::Hdmi) {
            return false;
        }
        let (written, _) = self.write_plan(&[(CONTROL, RESET), (RECOVERY, END_RECOVERY)]);
        // Retirement after the final store must not repeat the shutdown.
        written == 2
    }
}
