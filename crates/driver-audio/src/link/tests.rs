// SPDX-License-Identifier: MIT
//! Scripted slot registers from tests/drivers/hdmi_audio_slot_test.cpp and
//! hdmi_audio_mock/{platform,boot_device}.hpp at 2dd95007.
#![forbid(unsafe_code)]

mod events;
mod packet;
mod ring;

use super::diagnostics::{Message, Shape};
use super::notifications;
use super::packet::Slot;
use super::session::{self, Action, Report, Request, Session};
use super::{Bank, Link, Playback, Port, Register, Registers, Running, dma};
use crate::ffi::mapped::{describe, render};
use crate::format::StreamFormat;
use crate::loan::Loan;
use crate::sink::LpcmRates;
use crate::stream::Route;
use crate::transport::Ring;
use core::cell::RefCell;
use core::ffi::{CStr, c_void};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use pectin_kernel_iokit::{LifetimeMutex, LockGuard, Mapping};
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Event {
    #[default]
    None,
    Status,
    Config,
    Packet,
    SavedWord,
    Clock,
    Gate,
    Delay,
    Setup,
    Fault,
    Descriptor,
    Activate,
    Confirmation,
    Pause,
}

#[derive(Default)]
struct Trial {
    event: Event,
    occurrence: u32,
    reconnect: bool,
    hits: u32,
    changed: bool,
    stale: u32,
    words: u32,
    starts: u32,
    sleeps: u32,
    busy: u32,
    polls: u32,
    dma_reads: u32,
    transient: bool,
    pauses: u32,
    resets: u32,
    shutdown_writes: u32,
    stuck: bool,
    after_reset_busy: bool,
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

#[derive(Debug, PartialEq, Eq)]
struct Line {
    format: &'static CStr,
    shape: Shape,
    words: std::vec::Vec<u32>,
    text: Option<&'static CStr>,
    rendered: std::string::String,
}

struct Board {
    port: u32,
    mappings: [Mapping; 7],
    state: AtomicU32,
    running: u32,
    locked: bool,
    regs: BTreeMap<u64, u32>,
    // Reconnection borrows the generation while reporting both log lines.
    lines: RefCell<[Option<Line>; 2]>,
    trial: Trial,
}

impl Board {
    fn reconnect(&mut self) {
        // Reconnecting the same EDID sets ready in the next generation.
        let previous = self.state.load(Ordering::Acquire);
        assert!(notifications::publish(&self.state, previous));
        assert_eq!(
            self.state.load(Ordering::Acquire),
            (previous & !3).wrapping_add(4) | 1
        );
    }

    fn signal(&mut self, event: Event) {
        if self.trial.event != event {
            return;
        }
        self.trial.hits += 1;
        if self.trial.hits != self.trial.occurrence {
            return;
        }
        self.trial.changed = true;
        notifications::mark_invalid(&self.state);
        if self.trial.reconnect {
            self.reconnect();
        }
        assert_ne!(self.state.load(Ordering::Acquire), self.running);
    }

    fn window(&self, bank: Bank) -> (u64, u32) {
        // The two BCM2712 ports have separate audio and transmitter strides.
        let stride = u64::from(self.port) * 0x5000;
        match bank {
            Bank::Hdmi => (0x0010_7c70_1400 + stride, 0x200),
            Bank::Phy => (0x0010_7c70_1d00 + stride, 0x30),
            Bank::Rate => (0x0010_7c70_2000 + stride, 0x1c),
            Bank::Packet => (0x0010_7c70_3800 + stride, 0xb4),
            Bank::Mai => (0x0010_7c72_0010 + u64::from(self.port) * 0x20, 0x14),
            Bank::Clock => (0x0010_7c70_0000, 0x0c),
            Bank::Dma => (0x0010_0001_0a00, 0x100),
        }
    }

    fn address(&self, bank: Bank, offset: u32) -> u64 {
        let (base, size) = self.window(bank);
        assert!(offset.is_multiple_of(4) && offset + 4 <= size);
        base + u64::from(offset)
    }

    fn registers(&self) -> Port {
        Port {
            hdmi: self.address(Bank::Hdmi, 0),
            mai: self.address(Bank::Mai, 0),
            packet: self.address(Bank::Packet, 0),
            clock: self.address(Bank::Clock, 0),
            phy: self.address(Bank::Phy, 0),
            rate: self.address(Bank::Rate, 0),
            fifo: 0x0010_7c72_001c + u64::from(self.port) * 0x20,
            clock_gate: 8 << self.port,
        }
    }

    fn map(&mut self) {
        // As in the native fixture at d98e877e, addresses key the script.
        // Compare DMA10's base and length with the independent register map.
        assert!(self.registers().map(|bank, address, bytes| {
            let (base, size) = self.window(bank);
            assert_eq!((address, bytes), (base, size as usize));
            self.mappings[bank as usize].map(address, bytes, |start, _| start as usize)
        }));
    }

    fn word(&mut self, bank: Bank, offset: u32) -> &mut u32 {
        self.regs.entry(self.address(bank, offset)).or_default()
    }

    fn new(port: u32, armed: bool) -> Self {
        let mut board = Self {
            port,
            mappings: Default::default(),
            state: AtomicU32::new(1),
            running: 0,
            locked: false,
            regs: BTreeMap::new(),
            lines: RefCell::new([None, None]),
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
        self.borrow().state.load(Ordering::Acquire)
    }

    fn valid(&self, bank: Bank) -> bool {
        self.borrow().mappings[bank as usize].valid()
    }

    fn read(&self, register: Register) -> u32 {
        let mut board = self.borrow_mut();
        let (bank, offset) = register.address();
        if board.trial.changed && !matches!(bank, Bank::Dma) {
            board.trial.stale += 1;
        }
        let mut value = *board.word(bank, offset);
        if bank == Bank::Dma && board.trial.transient {
            board.trial.dma_reads += 1;
            *board.word(bank, offset) = 0;
        }
        match (bank, offset) {
            (Bank::Dma, 0) if value & 1 != 0 => {
                if board.trial.fail_dma {
                    board.trial.dma_reads += 1;
                    value = if board.trial.dma_reads <= 100 {
                        1 << 10
                    } else {
                        1
                    };
                }
                board.signal(Event::Confirmation);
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
                board.signal(Event::Status);
            }
            (Bank::Packet, _) => {
                board.trial.packet_reads += 1;
                if board.trial.packet_reads == board.trial.clock_on_read {
                    *board.word(Bank::Phy, VCO) ^= 1;
                }
                board.signal(Event::SavedWord);
            }
            (Bank::Hdmi, CONFIG) => board.signal(Event::Config),
            (Bank::Phy, VCO) => board.signal(Event::Clock),
            (Bank::Clock, _) => board.signal(Event::Gate),
            _ => (),
        }
        board.signal(Event::Fault);
        value
    }

    fn write(&self, register: Register, value: u32) {
        let mut board = self.borrow_mut();
        assert!(board.locked);
        let (bank, offset) = register.address();
        let addr = board.address(bank, offset);
        if !matches!(bank, Bank::Dma) {
            if board.trial.changed {
                board.trial.stale += 1;
            }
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
        match bank {
            Bank::Packet => board.signal(Event::Packet),
            Bank::Mai => board.signal(Event::Setup),
            Bank::Hdmi if offset != CONFIG => board.signal(Event::Setup),
            _ => (),
        }
        if matches!(bank, Bank::Dma) {
            match offset {
                4 => {
                    assert!(!board.trial.changed);
                    board.signal(Event::Descriptor);
                }
                0 if value & 1 != 0 => {
                    assert!(!board.trial.changed);
                    board.trial.starts += 1;
                    board.signal(Event::Activate);
                }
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
                    if board.trial.after_reset_busy {
                        *board.word(Bank::Dma, 0) |= 1 << 25;
                    }
                }
            }
        }
    }

    fn sleep_ms(&self, ms: u32) {
        assert_eq!(ms, 1);
        let mut board = self.borrow_mut();
        board.trial.sleeps += 1;
        board.signal(Event::Delay);
    }

    fn delay_us(&self, us: u32) {
        assert_eq!(us, 10);
        let mut board = self.borrow_mut();
        board.trial.pauses += 1;
        board.signal(Event::Pause);
    }

    fn port(&self) -> u32 {
        self.borrow().port
    }

    fn log(&self, uart: bool, message: Message<'_>) {
        let (format, shape, words) = message.parts();
        self.borrow().lines.borrow_mut()[usize::from(uart)] = Some(Line {
            format,
            shape,
            words: words.to_vec(),
            text: message.text(),
            rendered: render(message),
        });
    }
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

// IOLock allocation and ownership from hdmi_audio_mock/platform.hpp at
// 99165f7d. Only the kernel operations are scripted. The slot publication,
// failed allocation reread and guard drop are shared with the driver.
struct MockLock {
    slot: AtomicPtr<c_void>,
    available: bool,
}

impl MockLock {
    fn acquire<'a>(&'a self, io: &'a RefCell<Board>) -> Option<impl Drop + 'a> {
        let handle = LifetimeMutex::published(
            &self.slot,
            || {
                if self.available {
                    ptr::from_ref(self).cast_mut().cast()
                } else {
                    ptr::null_mut()
                }
            },
            |_| panic!("single-threaded allocation cannot lose publication"),
        );
        LockGuard::enter(
            handle,
            |_| {
                let mut board = io.borrow_mut();
                assert!(!board.locked);
                board.locked = true;
            },
            move |_| {
                let mut board = io.borrow_mut();
                assert!(board.locked);
                board.locked = false;
            },
        )
    }
}

struct Case {
    port: u32,
    chip: u32,
    armed: bool,
    format: StreamFormat,
    rates: [[u8; 3]; 3],
    io: RefCell<Board>,
    lock: MockLock,
    session: Session,
    running: Running,
    route: Route,
    ring: Ring,
    buffer: std::vec::Vec<u32>,
    physical: u64,
}

impl Case {
    fn new(port: u32, chip: u32, armed: bool, hz: u32) -> Self {
        Self {
            port,
            chip,
            armed,
            format: StreamFormat {
                hz,
                channels: 2,
                bits: 16,
            },
            rates: [[0x7f; 3]; 3],
            io: RefCell::new(Board::new(port, armed)),
            lock: MockLock {
                slot: AtomicPtr::new(ptr::null_mut()),
                available: true,
            },
            session: empty_session(),
            route: Route { dreq: 0, config: 0 },
            running: Running {
                state: 0,
                rm: 0,
                vco: 0,
                gate_mask: 0,
            },
            ring: Ring::new(),
            buffer: std::vec![0; 8 * 64 * 192 + 8],
            physical: 0,
        }
    }

    fn reset(&mut self) {
        *self.io.get_mut() = Board::new(self.port, self.armed);
        self.io.get_mut().running = self.running.state;
        self.session = empty_session();
        self.rates = [[0x7f; 3]; 3];
        assert_eq!(self.io.generation(), 1);
        assert_eq!(dma::channel(self.io.generation()), Some(10));
        self.io.get_mut().map();
        let request = self.request();
        let setup = dma::Setup {
            revision: self.chip,
            fifo: request.fifo,
            request: if self.port == 0 { 10 } else { 17 },
        };
        assert!(dma::prepare(
            &self.io,
            &mut self.route,
            setup,
            |bytes, alignment| {
                assert_ne!(*self.io.borrow_mut().word(Bank::Hdmi, CONFIG) & ENABLE, 0);
                // The original scripted pin checks in hdmi_audio_mock/platform.hpp.
                assert!(bytes <= size_of_val(self.buffer.as_slice()) && alignment == 16384);
                self.physical = PHYSICAL;
                Some(dma::Pinned {
                    physical: self.physical,
                    describe: |dma| describe(&mut self.ring, &mut self.buffer, dma),
                    release: || self.physical = 0,
                })
            },
            || false,
            || {},
        ));
    }

    fn paired_line(&mut self) -> &Line {
        let lines = self.io.get_mut().lines.get_mut();
        assert_eq!(lines[0], lines[1]);
        lines[0].as_ref().unwrap()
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
        notifications::mark_invalid(&self.io.get_mut().state);
    }

    fn reconnect_sink(&self, notify: impl FnOnce()) {
        // The activation and callback scripts reconnect the same saved EDID.
        let edid = [0; 128];
        notifications::reconnect(
            &self.io,
            &self.io.borrow().state,
            self.port,
            || Some(&edid),
            |bytes| bytes == edid,
            |_, _| unreachable!(),
            notify,
        );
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

    fn request(&self) -> Request {
        let port = self.io.borrow().registers();
        Request {
            state: self.io.generation(),
            revision: self.chip,
            gate_mask: port.clock_gate,
            config: self.route.config,
            format: self.format,
            physical: self.physical,
            fifo: port.fifo,
            dreq: self.route.dreq,
            interrupt: false,
            ring_valid: self.physical != 0 && !self.buffer.is_empty(),
        }
    }

    fn start(&mut self) -> bool {
        self.start_report(&mut Report::default())
    }

    fn start_report(&mut self, report: &mut Report) -> bool {
        let Some(_guard) = self.lock.acquire(&self.io) else {
            return false;
        };
        let request = self.request();
        let result = Playback::new(&self.io, self.running).launch(
            &mut self.session,
            &request,
            || LpcmRates { rates: self.rates },
            |running| {
                self.running = running;
                self.io.borrow_mut().running = running.state;
            },
            |plan| {
                let dma = request.configure(&self.ring, plan);
                describe(&mut self.ring, &mut self.buffer, dma)
            },
            report,
        );
        session::finish_launch(
            &self.io,
            &mut self.session,
            &request,
            result,
            report,
            || self.running,
        )
    }

    fn stop(&mut self) -> bool {
        self.shutdown(Action::Stop)
    }

    fn stop_transport(&mut self) -> bool {
        self.shutdown(Action::Transport)
    }

    fn shutdown(&mut self, action: Action) -> bool {
        let Some(_guard) = self.lock.acquire(&self.io) else {
            return false;
        };
        Playback::new(&self.io, self.running).finish(&mut self.session, self.route.config, action)
    }
}

fn each_configuration(mut check: impl FnMut(&mut Case)) {
    for port in [0, 1] {
        for chip in [0x53, 0x54] {
            for armed in [false, true] {
                for hz in [48_000, 44_100, 32_000, 96_000, 88_200, 192_000, 176_400] {
                    check(&mut Case::new(port, chip, armed, hz));
                }
            }
        }
    }
}
