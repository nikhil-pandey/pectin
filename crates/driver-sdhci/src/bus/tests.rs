//! Portable selection cases from tests/drivers/sdhci_host_test.cpp at 8668c06e.
//! Run the same register checks after card identification and directly at the bus switch.
#![forbid(unsafe_code)]

use core::cell::Cell;
use core::ffi::CStr;

use super::{Capabilities, Port, Tuner, Tuning, negotiate, slower};
use crate::card::CardKey;
use crate::command::{Host, Register};
use crate::{engine, retry, start};

const _: () = {
    assert!(super::host_control(0xffff, super::SDR104) == 0xfffb);
    assert!(super::host_control(0xffff, super::SDR50) == 0xff7a);
};

type Selection = (Option<&'static CStr>, u32);

struct Card {
    request: Cell<(bool, i32, u32)>,
    selected: Cell<Selection>,
    caps: Capabilities,
    time_left: bool,
    tuned: bool,
    readable: bool,
    selectable: bool,
    argument: Cell<u32>,
    index: Cell<u32>,
    switched: Cell<u32>,
    clocks: Cell<u32>,
    tuning: Cell<u32>,
    checks: Cell<u32>,
    control1: Cell<u32>,
    control2: Cell<u16>,
    mode_control: Cell<u16>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            request: Cell::default(),
            selected: Cell::default(),
            caps: Capabilities {
                access: 31,
                current: 15,
            },
            time_left: true,
            tuned: true,
            readable: true,
            selectable: true,
            argument: Cell::new(0),
            index: Cell::new(0),
            switched: Cell::new(0),
            clocks: Cell::new(0),
            tuning: Cell::new(0),
            checks: Cell::new(0),
            control1: Cell::new(0),
            control2: Cell::new(0xffff),
            mode_control: Cell::new(0),
        }
    }
}

impl Host for Card {
    fn write(&self, offset: Register, value: u32) {
        match offset {
            Register::Argument => self.argument.set(value),
            Register::Issue => self.index.set(value >> 24),
            _ => (),
        }
    }

    fn available(&self, _: u32) -> bool {
        true
    }

    fn poll(&self, event: u32, _: u64, _: u32) -> u32 {
        if self.index.get() == 19 {
            self.tuning.set(self.tuning.get() + 1);
            let tuned = if self.tuned { 0x80 } else { 0 };
            self.control2.set((self.control2.get() & !0xc0) | tuned);
        }
        event
    }

    fn receive(&self, bytes: &mut [u8]) {
        bytes.fill(0);
        if matches!(self.index.get(), 51 | 13) {
            return; // Optional SCR and SD Status reads during identification.
        }
        assert_eq!((self.index.get(), bytes.len()), (6, 64));
        let argument = self.argument.get();
        if argument == 0x00ff_ffff {
            bytes[13] = self.caps.access;
            bytes[7] = self.caps.current;
            return;
        }
        let mode = argument & 15;
        let expected = if mode == 1 {
            0
        } else {
            crate::tests::expected_limit(self.caps.current)
        };
        assert_eq!((argument >> 12) & 15, expected);
        self.switched.set(self.switched.get() * 10 + mode);
        bytes[16] = if self.selectable { mode as u8 } else { 15 };
    }

    fn read(&self, _: Register) -> u32 {
        if self.index.get() == 41 {
            0xc000_0000
        } else {
            0
        }
    }
    fn recover(&self) {}
    fn inhibited(&self, _: u32) {}
    fn busy_expired(&self, _: u32) {}
}

impl Tuner for Card {
    fn commands(&self) -> &impl Host {
        self
    }
    fn read_control2(&self) -> u16 {
        self.control2.get()
    }
    fn write_control2(&self, value: u16) {
        assert_eq!(self.switched.get() % 10, u32::from(value & 7));
        self.control2.set(value);
    }
    fn deadline(&self, us: u64) -> u64 {
        us
    }
    fn expired(&self, _: u64) -> bool {
        false
    }
}

impl Port for Card {
    type Snapshot = ();

    fn tuner(&self) -> &impl Tuner {
        self
    }
    fn time_left(&self, stage: &'static CStr) -> bool {
        stage == c"CMD2" || stage == c"bus speed switch" || self.time_left
    }
    fn read_control1(&self) -> u32 {
        self.control1.get()
    }
    fn write_control1(&self, value: u32) {
        self.control1.set(value);
    }
    fn prepare_clock(&self) -> u32 {
        // Save the control word before CMD19 changes the tuned and execute bits.
        self.mode_control.set(self.control2.get());
        200_000_000
    }
    fn start_clock(&self, hz: u32, _: u32) -> bool {
        if hz == 400_000 {
            return true; // The identification clock is outside the switch count.
        }
        self.clocks.set(self.clocks.get() + 1);
        (1..=200).contains(&(hz / 1_000_000))
    }
    fn blocks(&self) -> u64 {
        4
    }
    fn reader(&self, blocks: u32) -> impl retry::Port + '_ {
        Reader { card: self, blocks }
    }
    fn snapshot(&self, _: u32) {}
    fn matches(&self, (): (), _: u32) -> bool {
        self.checks.set(self.checks.get() + 1);
        self.readable
    }
    fn log_capabilities(&self, _: Capabilities) {}
    fn log_tuning(&self, _: u8, _: u32, _: Tuning, _: bool) {}
}

// The original controller fixture supplies its requested voltage and speed
// after identification. Keep one pass so a failed switch stays visible.
impl start::Port for Card {
    fn now(&self) -> u64 {
        0
    }
    fn delay(&self, _: u32) {}
    fn failed(&self, _: u32) {}
    fn report(&self, _: start::PowerReport) {}
    fn high_capacity(&self, _: bool) {}
    fn switch_voltage(&self) -> bool {
        true
    }
    fn voltage_ready(&self, _: u32) {}
    fn cid(&self, _: &[u32; 4]) {}
    fn rca(&self, _: u32) {}
    fn capacity(&self, _: u64, _: u64) {}
    fn wide(&self) {}
    fn scr(&self, _: &[u8; 8], _: bool) {}
    fn speed(&self, _: u8) {}
    fn disable_uhs(&self) -> bool {
        true
    }
    fn begin_pass(&self, _: bool) -> bool {
        true
    }
    fn mode_request(&self) -> start::ModeRequest {
        let (low_voltage, requested, speed_limit) = self.request.get();
        start::ModeRequest {
            low_voltage,
            requested,
            speed_limit,
        }
    }
    fn publish(&self, _: start::Identification, name: Option<&'static CStr>, mhz: u32) {
        self.selected.set((name, mhz));
    }
    fn report_retry(&self, _: bool) {}
    fn power_off(&self) {}
    fn finish(&self, _: bool, _: u64) {}
}

fn initialize(card: &Card, low_voltage: bool, requested: i32, speed_limit: u32) -> Selection {
    card.request.set((low_voltage, requested, speed_limit));
    card.selected.set((None, 0));
    if start::initialize(card) {
        card.selected.get()
    } else {
        (None, 0)
    }
}

// Both prefix reads complete via PIO. The card's
// snapshot comparison above supplies the verification result once per mode.
struct Reader<'a> {
    card: &'a Card,
    blocks: u32,
}

impl retry::Port for Reader<'_> {
    fn tuner(&self) -> &impl Tuner {
        self.card
    }
    fn admit(&self, _: u32) -> bool {
        true
    }
    fn settings(&self) -> retry::Settings {
        retry::Settings {
            mhz: 0,
            adma: false,
            low_voltage: false,
            recovering: true,
        }
    }
    fn request(&self) -> engine::Request {
        engine::Request {
            lba: 0,
            descriptor_address: 0,
            blocks: self.blocks,
            capacity: 4,
            read: true,
            high_capacity: true,
            auto_count: false,
            dma: false,
        }
    }
    fn engine(&self) -> impl engine::Port + '_ {
        Pio
    }
    fn absent(&self) -> bool {
        false
    }
    fn health(&self) -> super::Health {
        super::Health::default()
    }
    fn identity(&self) -> CardKey {
        CardKey {
            cid: [0; 4],
            blocks: 0,
        }
    }
    fn begin(&self, _: u32) -> bool {
        false
    }
    fn initialize(&self) -> bool {
        false
    }
    fn removed(&self) {}
    fn retune_failed(&self, _: u32) {}
    fn delay_us(&self, _: u32) {}
    fn failed(&self, _: bool) {}
    fn activity(&self, _: bool) {}
    fn publish(&self, _: super::Health) {}
    fn finish(&self, _: bool) {}
    fn offline(&self, _: u32) {}
}

struct Pio;

impl engine::Port for Pio {
    fn wait(&self, _: u32, _: u32) -> bool {
        true
    }
    fn read(&self, register: Register) -> u32 {
        if matches!(register, Register::Interrupt) {
            0x23
        } else {
            0
        }
    }
    fn poll(&self, event: u32, _: u64, _: u32) -> u32 {
        event
    }
    fn deadline(&self, us: u64) -> u64 {
        us
    }
    fn expired(&self, _: u64) -> bool {
        true
    }
    fn describe(&self, _: u32) -> u32 {
        0
    }
    fn write(&self, _: Register, _: u32) {}
    fn pause(&self, _: bool) {}
    fn block(&self, _: u32) {}
    fn clean_table(&self, _: u32) {}
    fn clean_data(&self, _: u32) {}
    fn error(&self, _: u32, _: u32, _: u32) {}
    fn timeout(&self, _: u32) {}
}

#[test]
fn speeds() {
    check_speeds(negotiate);
    check_speeds(initialize);
}

fn check_speeds(select: impl Fn(&Card, bool, i32, u32) -> Selection) {
    for bits in 0..=u8::MAX {
        let card = Card {
            caps: Capabilities {
                access: bits,
                current: bits,
            },
            ..Card::default()
        };
        let (mhz, mode) = if bits & 8 != 0 {
            (200, 3)
        } else if bits & 4 != 0 {
            (100, 2)
        } else if bits & 16 != 0 {
            (50, 4)
        } else {
            (50, 1)
        };
        assert_eq!(select(&card, true, 200, 0).1, mhz);
        assert_eq!(card.switched.get(), mode);
        assert_eq!(card.control1.get(), 4);
        match mode {
            3 => assert_eq!(card.mode_control.get(), 0xfffb),
            2 => assert_eq!(card.mode_control.get(), 0xff7a),
            _ => (),
        }
    }

    let card = Card {
        tuned: false,
        ..Card::default()
    };
    assert_eq!(select(&card, true, 200, 0).0, Some(c"UHS-DDR50"));
    assert_eq!(card.switched.get(), 324);
    assert_eq!(card.tuning.get(), 2);
    assert_eq!(card.checks.get(), 1);
    assert_eq!(card.clocks.get(), 5);

    let card = Card {
        readable: false,
        ..Card::default()
    };
    assert_eq!(select(&card, true, 200, 0).0, Some(c"UHS-SDR25"));
    assert_eq!(card.switched.get(), 3241);
    assert_eq!(card.tuning.get(), 2);
    assert_eq!(card.checks.get(), 3);
    assert_eq!(card.clocks.get(), 6);

    let mut card = Card {
        time_left: false,
        ..Card::default()
    };
    assert_eq!(select(&card, true, 100, 0).1, 0);
    assert_eq!(card.switched.get(), 0);
    card.selectable = false;
    assert_eq!(select(&card, false, 200, 0).1, 25);
    assert_eq!(card.switched.get(), 1);

    let card = Card::default();
    assert_eq!(select(&card, true, 24, 0).1, 24);
    assert_eq!(card.switched.get(), 0);
    assert_eq!(select(&card, false, 42, 0).1, 42);
    assert_eq!(card.switched.get(), 1);
}

#[test]
fn step_down_modes() {
    let select = |mhz| negotiate(&Card::default(), true, slower(mhz) as i32, 0).0;
    assert_eq!(select(200), Some(c"UHS-SDR50"));
    assert_eq!(select(100), Some(c"UHS-DDR50"));
    let card = Card::default();
    assert_eq!(negotiate(&card, true, slower(50) as i32, 0).1, 25);
    assert_eq!(card.switched.get(), 0);

    // These caps go through the production initializer's ModeRequest.
    assert_eq!(
        initialize(&Card::default(), true, 200, 100).0,
        Some(c"UHS-SDR50")
    );
    assert_eq!(
        initialize(&Card::default(), true, 100, 50).0,
        Some(c"UHS-DDR50")
    );
    let slowest = Card::default();
    assert_eq!(initialize(&slowest, true, 50, 25).1, 25);
    assert_eq!(slowest.switched.get(), 0);
}
