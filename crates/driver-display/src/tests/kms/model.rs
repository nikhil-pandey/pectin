// SPDX-License-Identifier: MIT
//! The register, lock and clock model from hdmi_kms_notify_test.cpp at f0ea123c.
//! Keep the expected register words, offsets and poll budgets independent.
//! HDMI settings retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.

use crate::ddc;
use crate::link::apertures::Mapper;
use crate::link::completion::{self, ModeSetResult};
use crate::link::drive::{Engine, Target};
use crate::link::pipeline::Region;
use crate::link::prepare::Session;
use crate::link::{AviImage, Plan, make_plan, metadata, phy};
use crate::link_ffi::transaction;
use crate::modes::{Detail, Timing};
use core::cell::{Cell, RefCell, RefMut};
use core::mem::MaybeUninit;
use core::sync::atomic::AtomicPtr;
use pectin_kernel_iokit::{LifetimeMutex, LockGuard};
use pectin_platform_mailbox_channel::Simulated;
use std::collections::BTreeMap;

pub const MODE: Timing = Timing {
    width: 1920,
    height: 1080,
    refresh: 60_000,
    detail: Detail {
        h_blank: 280,
        h_fp: 88,
        h_sw: 44,
        v_blank: 45,
        v_fp: 4,
        v_sw: 5,
        pclk_hz: 148_500_000,
    },
    flags: 4 | 8,
    vic: 16,
    preferred: false,
    hdr_peak: 0,
};

pub const STOP: u8 = 1;
pub const SCHEDULER: u8 = 2;
pub const IDLE: u8 = 4;
pub const ACTIVE: u8 = 8;
pub const ALIGNMENT: u8 = 16;
pub const AVI: u32 = 4;
pub const HDR: u32 = 128;

#[derive(Clone, Copy, PartialEq)]
pub enum Failure {
    Avi,
    Plan,
    Profile,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bank {
    Hvs,
    Video,
    Controller,
    Valve,
    Hdmi,
    Dvp,
    Phy,
    Rate,
    Packet,
    Csc,
}

use Bank::*;

#[derive(Clone, Copy)]
pub struct Request {
    pub enabled: bool,
    pub denied: Option<Bank>,
    pub empty_success: bool,
    pub accept: bool,
    pub notify: bool,
    pub address: u64,
    pub stride: u32,
    pub slot: u32,
    pub hdmi: bool,
    pub faults: u8,
    pub last: u8,
    pub fifo: u32,
    pub failure: Option<Failure>,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            enabled: true,
            denied: None,
            empty_success: false,
            accept: true,
            notify: true,
            address: 0x1_0000_0000,
            stride: 7680,
            slot: 0x600,
            hdmi: true,
            faults: 0,
            last: 0,
            fifo: 0xfff,
            failure: None,
        }
    }
}

#[derive(Default, PartialEq)]
enum Hdr {
    #[default]
    None,
    Waiting,
    Sent,
}

#[derive(Default)]
pub struct Trace {
    pub denials: u32,
    pub resets: usize,
    pub reset_values: [u32; 2],
    pub callbacks: u32,
    pub accesses: u32,
    pub writes: u32,
    pub clocks: u32,
    pub scdc: u32,
    pub rates: [u32; 3],
    pub enabled_clocks: u32,
    pub sink_config: u8,
    pub valve_writes: u32,
    pub scheduler_writes: u32,
    pub fifo_reads: u32,
    pub packet_words: u32,
    pub enables: u32,
    pub arms: u32,
    pub stop: u32,
    pub scheduler: u32,
    pub idle: u32,
    pub active: u32,
    hdr: Hdr,
}

#[derive(Default)]
pub struct Board {
    pub chip: u32,
    pub port: u32,
    pub ceiling: Cell<u32>,
    shared: [Cell<bool>; 3],
    ports: [[Cell<bool>; 7]; 2],
    slot: AtomicPtr<core::ffi::c_void>,
    held: Cell<bool>,
    locks: Cell<u32>,
    unlocks: Cell<u32>,
    engine: RefCell<Engine>,
    registers: RefCell<BTreeMap<(Bank, u32), u32>>,
}

struct Guard<'a> {
    board: &'a Board,
    request: Request,
    trace: RefCell<Trace>,
    injected: Cell<bool>,
}

impl Board {
    pub fn new(chip: u32, port: u32) -> Self {
        Self {
            chip,
            port,
            ceiling: Cell::new(700_000_000),
            ..Self::default()
        }
    }

    pub fn get(&self, bank: Bank, offset: u32) -> u32 {
        self.registers.borrow()[&(bank, offset)]
    }

    pub fn set(&self, bank: Bank, offset: u32, word: u32) {
        self.registers.borrow_mut().insert((bank, offset), word);
    }

    fn window(&self, bank: Bank) -> &Cell<bool> {
        let index = bank as usize;
        if index < 3 {
            &self.shared[index]
        } else {
            &self.ports[self.port as usize][index - 3]
        }
    }

    fn lock(&self) -> impl Drop + '_ {
        let expected = core::ptr::from_ref(&self.slot).cast_mut().cast();
        let handle =
            LifetimeMutex::published(&self.slot, || expected, |_| panic!("unexpected IOLockFree"));
        LockGuard::enter(
            handle,
            |lock| {
                assert_eq!(lock, expected);
                assert!(!self.held.replace(true));
                self.locks.set(self.locks.get() + 1);
            },
            move |lock| {
                assert_eq!(lock, expected);
                assert!(self.held.replace(false));
                self.unlocks.set(self.unlocks.get() + 1);
            },
        )
        .unwrap()
    }

    pub fn request(&self, timing: Timing, request: Request) -> Trace {
        let initial = if request.notify {
            0xaaaa_aaaa
        } else {
            0x5555_5555
        };
        self.set(Controller, 4, initial);
        let (out, trace) = self.mode(timing, request);
        if request.accept {
            assert!(out.ok);
            assert_eq!(out.pclk_hz, timing.detail.pclk_hz);
            assert_eq!(out.hvs_d0, self.chip == 0x54);
            assert!(trace.writes != 0 && trace.clocks != 0);
            if timing.detail.pclk_hz == 148_500_000 && timing.hdr_peak == 0 {
                assert_eq!(self.get(Phy, 0x2c), 0x407);
                assert_eq!(self.get(Rate, 0x18), 0x9810_0000);
            }
            let mask = if self.port == 0 { 1 << 1 } else { 1 << 2 };
            assert_eq!(trace.resets, 2);
            assert_eq!(trace.reset_values, [initial | mask, initial & !mask]);
            assert_eq!((out.waits.checked, out.waits.expired), (31, 0));
            assert_eq!((trace.scheduler, trace.fifo_reads), (1, 2));
            if timing.detail.pclk_hz > 340_000_000 {
                assert_eq!((trace.scdc, trace.sink_config), (2, 3));
            }
        }
        trace
    }

    pub fn mode(&self, timing: Timing, request: Request) -> (ModeSetResult, Trace) {
        let mut report = Report::new();
        let trace = self.apply(&Cell::new(timing), request, &mut report, || {});
        (report.finish(), trace)
    }

    pub(super) fn apply(
        &self,
        timing: &Cell<Timing>,
        request: Request,
        report: &mut Report,
        notify: impl FnOnce(),
    ) -> Trace {
        self.locks.set(0);
        self.unlocks.set(0);
        let mut target = Target {
            address: request.address,
            stride: request.stride,
            slot: request.slot,
            hdmi: request.hdmi,
            scdc: request.hdmi,
            ..Target::default()
        };
        let lock = self.lock();
        let guard = Guard {
            board: self,
            request,
            trace: RefCell::new(Trace {
                hdr: if timing.get().hdr_peak != 0 {
                    Hdr::Waiting
                } else {
                    Hdr::None
                },
                ..Trace::default()
            }),
            injected: Cell::new(false),
        };
        let mut engine = self.engine.borrow_mut();
        // SAFETY: The map, boot argument and clock scripts cannot reach
        // the caller cell. Only the post-validation callback reuses it.
        #[allow(unsafe_code, reason = "Model the original caller's timing lifetime")]
        let mut mode =
            unsafe { transaction::Request::borrowed(timing, &mut target, report.storage()) };
        let mailbox = Simulated::new(|words| guard.respond(words)).expect_immediate_reply();
        let accepted = transaction::program(
            Some(&mut engine),
            &guard,
            &mailbox,
            self.port,
            (&mut mode, Some(&guard)),
            None,
            || {
                if request.notify {
                    guard.before_program();
                    notify();
                }
            },
        );
        assert_eq!(accepted, request.accept);
        if request.failure.is_some() {
            assert!(guard.injected.get());
        }
        if !accepted {
            assert_eq!(report.0, [0; 52]);
            assert_eq!(guard.trace.borrow().accesses, 0);
        }
        let trace = guard.trace.take();
        drop(engine);
        drop(lock);
        assert!(!self.held.get());
        assert_eq!((self.locks.get(), self.unlocks.get()), (1, 1));
        assert_eq!(trace.callbacks, u32::from(request.accept && request.notify));
        trace
    }
}

// Start with the original 0xff bytes, including the two invalid C++ bools.
// Borrow them as uninitialized storage until the mode setter has cleared them.
#[repr(align(4))]
pub(super) struct Report([u8; 52]);

impl Report {
    pub(super) fn new() -> Self {
        Self([0xff; 52])
    }

    #[allow(
        unsafe_code,
        reason = "Borrow the poisoned result as uninitialized storage"
    )]
    fn storage(&mut self) -> &mut MaybeUninit<ModeSetResult> {
        const {
            assert!(size_of::<ModeSetResult>() == 52 && align_of::<ModeSetResult>() == 4);
        }
        // SAFETY: The aligned byte array is exclusively borrowed and large enough.
        // ModeSetResult has no padding, so every byte remains initialized.
        unsafe { &mut *self.0.as_mut_ptr().cast() }
    }

    #[allow(
        unsafe_code,
        reason = "Check both booleans before interpreting the native result"
    )]
    pub(super) fn initialized(&mut self) -> &mut ModeSetResult {
        assert!(self.0[0] <= 1 && self.0[1] <= 1);
        // SAFETY: All bytes are initialized and the remaining fields are integers.
        unsafe { self.storage().assume_init_mut() }
    }

    fn finish(mut self) -> ModeSetResult {
        core::mem::take(self.initialized())
    }
}

impl Mapper for Guard<'_> {
    type Window = Cell<bool>;

    fn shared(&self) -> &[Self::Window; 3] {
        &self.board.shared
    }

    fn ports(&self) -> &[[Self::Window; 7]; 2] {
        &self.board.ports
    }

    fn chip_id(&self) -> u32 {
        assert!(self.board.held.get() && self.trace.borrow().callbacks == 0);
        self.board.chip
    }

    fn valid(&self, window: &Self::Window) -> bool {
        window.get()
    }

    fn map(&self, window: &Self::Window) -> bool {
        assert!(self.board.held.get());
        assert_eq!(
            (self.trace.borrow().callbacks, self.trace.borrow().accesses),
            (0, 0)
        );
        if let Some(bank) = self.request.denied
            && core::ptr::eq(window, self.board.window(bank))
        {
            self.trace.borrow_mut().denials += 1;
            return self.request.empty_success;
        }
        window.set(true);
        true
    }
}

impl Session for Guard<'_> {
    fn enabled(&self) -> bool {
        crate::link::prepare::enabled(|key, value, bytes| {
            assert!(self.board.held.get() && self.trace.borrow().callbacks == 0);
            assert_eq!(key, c"pi5_kms");
            assert_eq!(bytes, 4);
            *value = u32::from(self.request.enabled);
            1
        })
    }

    fn avi(&self, timing: &Timing) -> Option<AviImage> {
        assert!(self.board.held.get());
        if self.request.failure == Some(Failure::Avi) {
            self.injected.set(true);
            return None;
        }
        metadata(
            timing.width,
            timing.height,
            timing.vic,
            timing.hdr_peak != 0,
        )
    }

    fn plan(&self, hz: u32) -> Plan {
        assert!(self.board.held.get());
        if self.request.failure == Some(Failure::Profile) {
            self.injected.set(true);
            let mut plan = make_plan(hz).unwrap();
            plan.profile = 3;
            return plan;
        }
        if self.request.failure == Some(Failure::Plan) {
            self.injected.set(true);
            return Plan::default();
        }
        assert!(self.request.failure.is_none());
        make_plan(hz).unwrap_or_default()
    }
}

impl Guard<'_> {
    fn before_program(&self) {
        assert!(self.board.held.get() && self.request.accept && self.request.notify);
        assert!(self.shared().iter().all(Cell::get));
        assert!(self.ports()[self.board.port as usize].iter().all(Cell::get));
        let mut trace = self.trace.borrow_mut();
        assert_eq!((trace.accesses, trace.callbacks), (0, 0));
        trace.callbacks += 1;
    }

    fn programming(&self) -> RefMut<'_, Trace> {
        let mut trace = self.trace.borrow_mut();
        assert!(self.board.held.get() && self.request.accept);
        assert_eq!(trace.callbacks, u32::from(self.request.notify));
        trace.accesses += 1;
        trace
    }

    fn matches(&self, bit: u8, count: &mut u32, limit: u32) -> bool {
        *count += 1;
        assert!(*count <= limit);
        self.request.faults & bit == 0 && (self.request.last & bit == 0 || *count == limit)
    }
}

impl Guard<'_> {
    fn respond(&self, words: &mut [u32]) -> bool {
        assert!(matches!(words.len(), 8 | 9));
        assert!(self.request.failure.is_none());
        match words[2] {
            0x30004 => {
                assert!(self.board.held.get());
                assert_eq!(
                    (self.trace.borrow().callbacks, self.trace.borrow().accesses),
                    (0, 0)
                );
                words[6] = self.board.ceiling.get();
            }
            tag @ (0x38001 | 0x38002) => {
                let mut trace = self.programming();
                let index = match words[5] {
                    13 => 0,
                    14 => 1,
                    16 => 2,
                    _ => panic!("unknown clock"),
                };
                if tag == 0x38001 {
                    assert_eq!(words[6], 1);
                    trace.enabled_clocks |= 1 << index;
                } else {
                    trace.rates[index] = words[6];
                    trace.clocks += 1;
                }
            }
            _ => panic!("unexpected clock request"),
        }
        words[1] = 0x8000_0000;
        words[4] = 0x8000_0008;
        true
    }
}

struct Registers<'a, 'b, const BYTES: u32> {
    guard: &'a Guard<'b>,
    bank: Bank,
}

impl<const BYTES: u32> Region for Registers<'_, '_, BYTES> {
    const BYTES: u32 = BYTES;

    fn valid(&self) -> bool {
        self.guard.board.window(self.bank).get()
    }

    fn read(&self, offset: u32) -> Option<u32> {
        assert!(self.valid() && offset.is_multiple_of(4) && offset <= BYTES - 4);
        let guard = self.guard;
        let mut trace = guard.programming();
        let word = *guard
            .board
            .registers
            .borrow_mut()
            .entry((self.bank, offset))
            .or_default();
        Some(match (self.bank, offset) {
            (Valve, 4) if trace.valve_writes == 1 => {
                if guard.matches(STOP, &mut trace.stop, 6) {
                    word & !1
                } else {
                    word | 1
                }
            }
            (Hdmi, 0xe8) if trace.scheduler_writes == 2 => {
                if guard.matches(SCHEDULER, &mut trace.scheduler, 201) == guard.request.hdmi {
                    word | 2
                } else {
                    word & !2
                }
            }
            (Hdmi, 0xcc) => match trace.hdr {
                Hdr::Waiting => 0,
                Hdr::Sent => {
                    trace.hdr = Hdr::None;
                    HDR
                }
                Hdr::None if trace.enables != 0 => {
                    if guard.matches(ACTIVE, &mut trace.active, 51) {
                        AVI
                    } else {
                        0
                    }
                }
                Hdr::None => {
                    if guard.matches(IDLE, &mut trace.idle, 51) {
                        0
                    } else {
                        AVI
                    }
                }
            },
            (Hdmi, 0x7c) => {
                assert!(trace.fifo_reads < 12);
                let level = (guard.request.fifo >> trace.fifo_reads) & 1;
                trace.fifo_reads += 1;
                if level != 0 {
                    word | (1 << 14)
                } else {
                    word & !(1 << 14)
                }
            }
            _ => word,
        })
    }

    fn write(&self, offset: u32, value: u32) {
        assert!(self.valid() && offset.is_multiple_of(4) && offset <= BYTES - 4);
        let board = self.guard.board;
        let mut trace = self.guard.programming();
        trace.writes += 1;
        let heads = [[0x3c, 0x5c], [0x110, 0x150]];
        match (self.bank, offset) {
            (Valve, 4) => trace.valve_writes += 1,
            (Hdmi, 0xe8) => trace.scheduler_writes += 1,
            (Hdmi, 0xc4) => {
                if value & AVI != 0 {
                    trace.enables += 1;
                }
                if trace.hdr == Hdr::Waiting && value & HDR != 0 {
                    trace.hdr = Hdr::Sent;
                }
            }
            (Packet, _) if trace.hdr == Hdr::Waiting => {
                assert!((7 * 0x24..8 * 0x24).contains(&offset));
            }
            (Packet, _) => {
                assert_ne!(trace.idle, 0);
                assert_eq!(self.guard.request.faults & IDLE, 0);
                assert_eq!(trace.enables, 0);
                trace.packet_words += 1;
            }
            (Hvs, _) if offset == heads[usize::from(board.chip == 0x54)][board.port as usize] => {
                assert_eq!(value, self.guard.request.slot);
                trace.arms += 1;
            }
            (Controller, 4) => {
                let index = trace.resets;
                assert!(index < 2);
                trace.reset_values[index] = value;
                trace.resets += 1;
            }
            _ => {}
        }
        board.set(self.bank, offset, value);
    }
}

impl<'b> Guard<'b> {
    fn registers<const BYTES: u32>(&self, bank: Bank) -> Registers<'_, 'b, BYTES> {
        Registers { guard: self, bank }
    }
}

impl phy::Bus for Guard<'_> {
    fn write_phy(&self, offset: u32, value: u32) {
        self.registers::<0x300>(Phy).write(offset, value);
    }

    fn write_rate(&self, offset: u32, value: u32) {
        self.registers::<0x80>(Rate).write(offset, value);
    }

    fn read_phy(&self, offset: u32) -> Option<u32> {
        self.registers::<0x300>(Phy).read(offset)
    }

    fn delay_us(&self, _: u32) {
        self.programming();
    }

    fn sleep_ms(&self, _: u32) {
        self.programming();
    }
}

impl completion::Bus for Guard<'_> {
    fn hdmi(&self) -> impl Region {
        self.registers::<0x300>(Hdmi)
    }

    fn dvp(&self) -> impl Region {
        self.registers::<0x200>(Dvp)
    }

    fn valve(&self) -> impl Region {
        self.registers::<0x100>(Valve)
    }

    fn csc(&self) -> impl Region {
        self.registers::<0x80>(Csc)
    }

    fn video(&self) -> impl Region {
        self.registers::<0x100>(Video)
    }

    fn hvs(&self) -> impl Region {
        self.registers::<0x1a000>(Hvs)
    }

    fn controller(&self) -> impl Region {
        self.registers::<0x10>(Controller)
    }

    fn packet(&self) -> impl Region {
        self.registers::<0x200>(Packet)
    }

    fn separate_packet_bank(&self) -> bool {
        true
    }

    fn dsb_sy(&self) {}
    fn unconfirmed_hdr(&self, _: u32) {}
    fn report(&self, _: u32, _: &Timing, _: u8, _: &ModeSetResult, _: bool, _: bool) {}

    fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool {
        let controllers = [0x107d508200, 0x107d508280];
        ddc::scdc(controllers[port as usize], offset, value, |pages| {
            self.programming();
            assert_eq!(port, self.board.port);
            assert_eq!(
                pages.start + pages.displacement,
                controllers[self.board.port as usize]
            );
            assert_eq!(pages.length, 16384);
            Some(self)
        })
    }
}

impl ddc::Bus for &Guard<'_> {
    fn read(&self, offset: u32) -> u32 {
        match offset {
            0x28 => 0,
            0x2c => 2, // Acknowledge every SCDC write.
            _ => panic!("unexpected controller read"),
        }
    }

    fn write(&self, offset: u32, value: u32) {
        assert!(offset.is_multiple_of(4) && offset < 0x58);
        if offset == 0 {
            assert_eq!(value, 0xa8);
        }
        if offset == 4 {
            assert_eq!(value & 0xff, 0x20);
            let mut trace = self.trace.borrow_mut();
            trace.sink_config = (value >> 8) as u8;
            trace.scdc += 1;
        }
    }

    fn now(&self) -> u64 {
        0
    }
    fn delay(&self, _: u32) {
        self.programming();
    }
}
