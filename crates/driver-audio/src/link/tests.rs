// SPDX-License-Identifier: MIT
//! Scripted slot registers from tests/drivers/hdmi_audio_slot_test.cpp and
//! hdmi_audio_mock/{platform,boot_device}.hpp at 2dd95007.
#![forbid(unsafe_code)]

mod packet;

use super::dma::{self, Fault, Start};
use super::packet::Slot;
use super::session::{Acquire, Session, Stop};
use super::{Bank, Link, Playback, Register, Registers, Running};
use crate::format::StreamFormat;
use crate::loan::Loan;
use crate::sink::LpcmRates;
use crate::stream::{Plan, Route, dma_route};
use crate::transport::{Dma, Ring};
use core::cell::RefCell;
use std::collections::BTreeMap;

// Independent byte offsets, lengths and values from the native register trace.
const CONFIG: u32 = 0xc4;
const STATUS: u32 = 0xcc;
const ENABLE: u32 = 1 << 16;
const SLOT: u32 = 1 << 4;
const AUDIO: u32 = 0x90;
const RATE: u32 = 0x18;
const VCO: u32 = 0x2c;
const HPD: u32 = 0x1c8;
const SCHEDULER: u32 = 0xe8;
const PHYSICAL: u64 = 0x20_0000;

#[derive(Default)]
struct Trial {
    words: u32,
    starts: u32,
    sleeps: u32,
    busy: u32,
    polls: u32,
    dma_reads: u32,
    resets: u32,
    shutdown_writes: u32,
    stuck: bool,
    fail_dma: bool,
    busy_on_dma_error: u32,
    change_clock_on_acquire: bool,
    drop_word: u32,
    drop_config: u32,
    configs: u32,
    arms: u32,
    other_writes: u32,
    change_on_poll: u32,
    corrupt_after: u32,
    clock_on_read: u32,
    packet_reads: u32,
    refuse_active: bool,
}

struct Board {
    port: u32,
    state: u32,
    locked: bool,
    regs: BTreeMap<u64, u32>,
    trial: Trial,
}

impl Board {
    fn address(&self, bank: Bank, offset: u32) -> u64 {
        // The two BCM2712 ports have separate audio and transmitter strides.
        let stride = u64::from(self.port) * 0x5000;
        let (base, size) = match bank {
            Bank::Hdmi => (0x0010_7c70_1400 + stride, 0x200),
            Bank::Phy => (0x0010_7c70_1d00 + stride, 0x30),
            Bank::Rate => (0x0010_7c70_2000 + stride, 0x1c),
            Bank::Packet => (0x0010_7c70_3800 + stride, 0xb4),
            Bank::Mai => (0x0010_7c72_0010 + u64::from(self.port) * 0x20, 0x14),
            Bank::Clock => (0x0010_7c70_0000, 0x0c),
            Bank::Dma => (0x0010_0001_0a00, 0x100),
        };
        assert!(offset.is_multiple_of(4) && offset + 4 <= size);
        base + u64::from(offset)
    }

    fn word(&mut self, bank: Bank, offset: u32) -> &mut u32 {
        self.regs.entry(self.address(bank, offset)).or_default()
    }

    fn new(port: u32, armed: bool) -> Self {
        let mut board = Self {
            port,
            state: 1,
            locked: false,
            regs: BTreeMap::new(),
            trial: Trial::default(),
        };
        *board.word(Bank::Hdmi, HPD) = 1;
        *board.word(Bank::Hdmi, SCHEDULER) = 2;
        *board.word(Bank::Hdmi, CONFIG) = ENABLE | 4 | if armed { SLOT } else { 0 };
        *board.word(Bank::Clock, 8) = 8 << port;
        *board.word(Bank::Rate, RATE) = 0x9810_0000;
        *board.word(Bank::Phy, 0x1c) = 0x2036;
        *board.word(Bank::Phy, 0x28) = 9;
        *board.word(Bank::Phy, VCO) = 0x407;
        *board.word(Bank::Hdmi, 0xec) = 88 << 16 | 1920;
        *board.word(Bank::Hdmi, 0xf0) = 148 << 16 | 44;
        for i in 0..9 {
            *board.word(Bank::Packet, AUDIO + 4 * i) = 123 + i;
        }
        board
    }
}

impl Registers for RefCell<Board> {
    fn generation(&self) -> u32 {
        self.borrow().state
    }

    fn valid(&self, _: Bank) -> bool {
        true
    }

    fn read(&self, register: Register) -> u32 {
        let mut board = self.borrow_mut();
        let (bank, offset) = register.address();
        let mut value = *board.word(bank, offset);
        match (bank, offset) {
            (Bank::Dma, 0) if board.trial.fail_dma && value & 1 != 0 => {
                board.trial.dma_reads += 1;
                value = if board.trial.dma_reads <= 100 {
                    1 << 10
                } else {
                    1
                };
            }
            (Bank::Hdmi, STATUS) => {
                if board.trial.change_clock_on_acquire && board.trial.polls == 0 {
                    *board.word(Bank::Rate, RATE) ^= 1;
                }
                board.trial.polls += 1;
                value = *board.word(Bank::Hdmi, CONFIG) & 0xffff;
                if board.trial.refuse_active {
                    value &= !SLOT;
                }
                if board.trial.change_on_poll == board.trial.polls {
                    *board.word(Bank::Packet, AUDIO + 32) ^= 1;
                }
                if board.trial.busy != 0 {
                    board.trial.busy -= 1;
                    value |= SLOT;
                }
            }
            (Bank::Packet, _) => {
                board.trial.packet_reads += 1;
                if board.trial.packet_reads == board.trial.clock_on_read {
                    *board.word(Bank::Phy, VCO) ^= 1;
                }
            }
            _ => (),
        }
        value
    }

    fn write(&self, register: Register, value: u32) {
        let mut board = self.borrow_mut();
        assert!(board.locked);
        let (bank, offset) = register.address();
        let addr = board.address(bank, offset);
        if !matches!(bank, Bank::Dma) {
            board.trial.other_writes += 1;
        }
        match (bank, offset) {
            (Bank::Hdmi, CONFIG) => {
                board.trial.configs += 1;
                if board.trial.configs == board.trial.drop_config {
                    return;
                }
                board.trial.arms += u32::from(value & SLOT != 0);
            }
            (Bank::Packet, _) => {
                let config = *board.word(Bank::Hdmi, CONFIG);
                assert_eq!(config & SLOT, 0);
                assert_ne!(config & ENABLE, 0);
                board.trial.words += 1;
                if board.trial.words == board.trial.drop_word {
                    return;
                }
                if board.trial.words == board.trial.corrupt_after {
                    *board.word(Bank::Packet, AUDIO) ^= 1;
                }
            }
            _ => (),
        }
        board.regs.insert(addr, value);
        if matches!(bank, Bank::Dma) {
            match offset {
                4 => (),
                0 if value & 1 != 0 => board.trial.starts += 1,
                0 => {
                    assert_eq!(value, 0x300);
                    board.trial.shutdown_writes += 1;
                }
                _ => {
                    assert!(
                        offset == 0x0c
                            && value & (1 << 23) != 0
                            && board.trial.shutdown_writes == 2
                    );
                    board.trial.resets += 1;
                    if board.trial.fail_dma {
                        board.trial.busy = board.trial.busy_on_dma_error;
                    }
                    if !board.trial.stuck {
                        *board.word(Bank::Dma, 4) = 0;
                    }
                }
            }
        }
    }

    fn sleep_ms(&self, ms: u32) {
        assert_eq!(ms, 1);
        self.borrow_mut().trial.sleeps += 1;
    }

    fn delay_us(&self, us: u32) {
        assert_eq!(us, 10);
    }

    // The native fixture inspects both diagnostic outputs.
    fn restore_timeout(&self, _: u32) {}
    fn mai_busy(&self, _: u32) {}
}

fn empty_session() -> Session {
    Session {
        slot: Slot {
            loan: Loan {
                state: 0,
                original_enabled: false,
                expected_enabled: false,
                token: 0,
                original: [0; 9],
                expected: [0; 9],
            },
            quiesced: false,
            enable_only: false,
            armed: false,
        },
        owned: false,
        ungated: false,
        dma_stuck: false,
    }
}

struct Case {
    port: u32,
    chip: u32,
    armed: bool,
    hz: u32,
    io: RefCell<Board>,
    session: Session,
    running: Running,
    route: Route,
    ring: Ring,
    buffer: std::vec::Vec<u32>,
}

impl Case {
    fn new(port: u32, chip: u32, armed: bool, hz: u32) -> Self {
        Self {
            port,
            chip,
            armed,
            hz,
            io: RefCell::new(Board::new(port, armed)),
            session: empty_session(),
            route: dma_route(port, chip, if port == 0 { 10 } else { 17 }),
            running: Running {
                state: 0,
                rm: 0,
                vco: 0,
                gate_mask: 0,
            },
            ring: Ring::new(),
            buffer: std::vec![0; 8 * 64 * 192 + 8],
        }
    }

    fn reset(&mut self) {
        *self.io.get_mut() = Board::new(self.port, self.armed);
        self.session = empty_session();
        assert!(
            (Link {
                io: &self.io,
                state: 1
            })
            .active()
        );
        assert!(dma::idle(&self.io, None));
        assert_ne!(*self.word(Bank::Hdmi, CONFIG) & ENABLE, 0);
        self.describe(None);
    }

    fn trial(&mut self) -> &mut Trial {
        &mut self.io.get_mut().trial
    }

    fn clear(&mut self) {
        *self.trial() = Trial::default();
    }

    fn word(&mut self, bank: Bank, offset: u32) -> &mut u32 {
        self.io.get_mut().word(bank, offset)
    }

    fn pending(&self) -> bool {
        self.session.slot.loan.pending()
    }

    fn invalidate(&mut self) {
        self.io.get_mut().state |= 2;
    }

    fn snapshot(&self) -> BTreeMap<u64, u32> {
        self.io.borrow().regs.clone()
    }

    fn original(&mut self) {
        for i in 0..9 {
            assert_eq!(*self.word(Bank::Packet, AUDIO + 4 * i), 123 + i);
        }
        assert_eq!(*self.word(Bank::Hdmi, CONFIG) & SLOT != 0, self.armed);
    }

    fn describe(&mut self, plan: Option<&Plan>) {
        if let Some(plan) = plan {
            self.ring.configure(plan.iec_rate, plan.word_length, 2);
        }
        let dma = Dma {
            physical: PHYSICAL,
            fifo: 0x0010_7c72_001c + u64::from(self.port) * 0x20,
            request: self.route.dreq,
            interrupt: false,
        };
        let (samples, descriptor) = self.buffer.split_at_mut(8 * 64 * 192);
        assert!(self.ring.describe(
            dma,
            |words| descriptor.copy_from_slice(&words),
            |index, word| samples[index] = word,
        ));
    }

    fn start(&mut self) -> bool {
        assert!(!self.io.get_mut().locked);
        self.io.get_mut().locked = true;
        let active = self.start_locked();
        self.io.get_mut().locked = false;
        active
    }

    fn start_locked(&mut self) -> bool {
        let state = self.io.generation();
        if self.session.owned
            || self.session.dma_stuck
            || !Playback::new(&self.io, self.running).begin(&mut self.session)
            || state & 3 != 1
        {
            return false;
        }
        let link = Link {
            io: &self.io,
            state,
        };
        let Some(probe) = link.probe() else {
            return false;
        };
        let mut fault = Fault {
            cs: 0,
            cb: 0,
            debug: 0,
        };
        if probe.hotplug & 1 == 0
            || probe.scheduler & 2 == 0
            || !dma::idle(&self.io, Some(&mut fault))
            || probe.config & ENABLE == 0
        {
            return false;
        }
        let sink = LpcmRates {
            rates: [[0x7f; 3]; 3],
        };
        let format = StreamFormat {
            hz: self.hz,
            channels: 2,
            bits: 16,
        };
        let Ok(plan) = probe.mode.plan(sink, format, self.chip) else {
            return false;
        };
        self.running = Running {
            state,
            rm: probe.mode.rm,
            vco: probe.mode.vco,
            gate_mask: 8 << self.port,
        };
        let play = Playback::new(&self.io, self.running);
        if !matches!(play.acquire(&mut self.session), Acquire::Ready) {
            return false;
        }
        self.describe(Some(&plan));
        let play = Playback::new(&self.io, self.running);
        if matches!(
            play.start(
                &mut self.session.slot,
                &plan,
                PHYSICAL,
                self.route.config,
                &mut fault
            ),
            Start::Active
        ) && self.io.generation() == state
        {
            return true;
        }
        play.stop(&mut self.session, self.route.config, false);
        false
    }

    fn stop(&mut self) -> bool {
        self.shutdown(false)
    }

    fn stop_transport(&mut self) -> bool {
        self.shutdown(true)
    }

    fn shutdown(&mut self, transport: bool) -> bool {
        assert!(!self.io.get_mut().locked);
        self.io.get_mut().locked = true;
        let result = Playback::new(&self.io, self.running).stop(
            &mut self.session,
            self.route.config,
            transport,
        );
        self.io.get_mut().locked = false;
        matches!(result, Stop::Complete | Stop::Pending)
    }
}
