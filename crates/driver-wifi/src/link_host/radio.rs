//! The simulated bus, time source and DAT1 state used by the radio worker.
//! One test thread owns the radio. No borrow spans a call into the driver.
#![allow(unsafe_code, reason = "initializing the synchronous FIFO buffers")]

use super::firmware::Firmware;
use core::cell::{Cell, RefCell};
use core::mem::MaybeUninit;
use std::thread_local;

const TRANSPORT_LIMIT_US: u64 = 7_000_000;
pub(super) const INTERRUPT_SLOTS: u32 = 128;

thread_local! {
    static RADIO: RefCell<Firmware> = RefCell::new(Firmware::default());
    static CLOCK: Cell<u64> = const { Cell::new(0) };
    static REGISTRATIONS: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn with<T>(f: impl FnOnce(&mut Firmware) -> T) -> T {
    RADIO.with_borrow_mut(f)
}

pub(super) fn reset_registrations() {
    REGISTRATIONS.set(0);
}

pub(super) fn registrations() -> u32 {
    REGISTRATIONS.get()
}

pub(super) fn register() -> bool {
    let used = registrations();
    if used == INTERRUPT_SLOTS {
        return false;
    }
    REGISTRATIONS.set(used + 1);
    true
}

pub(crate) fn now() -> u64 {
    CLOCK.get()
}

fn advance(us: u64) -> u64 {
    CLOCK.set(now() + us);
    now()
}

pub(crate) fn renew() {
    with(|radio| radio.deadline = now() + TRANSPORT_LIMIT_US);
}

#[derive(Default)]
pub(crate) struct Interrupt {
    registered: Cell<bool>,
    armed: Cell<bool>,
    count: Cell<u32>,
}

impl Interrupt {
    pub fn start(&self) -> bool {
        if !register() {
            return false;
        }
        self.registered.set(true);
        self.rearm()
    }

    pub fn rearm(&self) -> bool {
        self.armed.set(self.registered.get());
        true
    }

    pub fn wait(&self, deadline: u64) {
        assert!(self.armed.get());
        let next = with(|radio| radio.next_frame().unwrap_or(deadline).min(deadline));
        CLOCK.set(now().max(next));
        if next < deadline {
            self.armed.set(false);
            self.count.set(self.count.get() + 1);
        }
    }

    pub fn count(&self) -> u32 {
        self.count.get()
    }
}

pub(crate) struct Bus;

impl crate::link::Port for Bus {
    fn read(&mut self, address: u32) -> Option<u32> {
        let time = advance(20);
        with(|radio| {
            let value = radio.read32(time, address);
            (time < radio.deadline).then_some(value)
        })
    }

    fn write(&mut self, _: u32, _: u32) -> Option<()> {
        let time = advance(20);
        with(|radio| (time < radio.deadline).then_some(()))
    }

    fn read_frame(&mut self, bytes: &mut [MaybeUninit<u8>]) -> bool {
        let time = advance(50);
        with(|radio| {
            if time >= radio.deadline {
                return false;
            }
            bytes.fill(MaybeUninit::new(0));
            // SAFETY: The full FIFO request including padding was just zeroed.
            radio.read(time, unsafe { bytes.assume_init_mut() });
            true
        })
    }
    fn write_frame(&mut self, bytes: &[u8]) -> bool {
        let time = advance(50);
        with(|radio| {
            if time >= radio.deadline {
                return false;
            }
            radio.command(time, bytes);
            true
        })
    }
    fn now_us(&self) -> u64 {
        now()
    }
    fn sleep_ms(&mut self, ms: u32) {
        advance(ms.wrapping_mul(1000).into());
    }
    fn halted(&self, _: u32) {}
    fn ready(&self, _: u32, _: u32) {}
}
