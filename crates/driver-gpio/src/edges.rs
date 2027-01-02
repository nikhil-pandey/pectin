//! Bank 0 register access and event delivery from drivers/gpio/edges.hpp at 7c25e93f.
#![allow(
    unsafe_code,
    reason = "Mapped Bank 0 and event fields under the shared edge lock"
)]

use crate::controller::{EdgeGuard, Object, Reply, ServiceGuard};
use crate::events::Events;
use crate::interrupts;
use crate::pins::{PIN_COUNT, Pin, Region, Register, Registers};
use core::cell::UnsafeCell;
use core::mem::offset_of;
use pectin_kernel_iokit::Mapping;

#[repr(C)]
pub(super) struct Bank {
    pub control: Mapping,
    pub pads: Mapping,
    pub rio: Mapping,
}

impl Bank {
    fn address(&self, register: Register) -> (&Mapping, usize) {
        let (region, offset) = register.address();
        let mapping = match region {
            Region::Control => &self.control,
            Region::Pads => &self.pads,
            Region::Rio => &self.rio,
        };
        (mapping, offset as usize)
    }

    pub fn level(&self, pin: Pin) -> u32 {
        // SAFETY: Each pin's status is an aligned word in the control window.
        (unsafe { self.control.read32(8 * pin.number() as usize) } >> 17) & 1
    }

    pub fn mux(&self, number: u32, function: u32, bias: u32, output: Option<bool>, fast: bool) {
        if let Some(pin) = Pin::new(number) {
            let mut registers = self;
            pin.mux(&mut registers, function, bias, output, fast);
        }
    }
}

impl Registers for &Bank {
    fn read(&self, register: Register) -> u32 {
        let (bank, offset) = self.address(register);
        // SAFETY: pins.rs constructs only aligned words in Bank 0's mapped windows.
        unsafe { bank.read32(offset) }
    }

    fn write(&mut self, register: Register, value: u32) {
        let (bank, offset) = self.address(register);
        // SAFETY: The aligned device words are outside Rust memory. IRQs
        // can access GPIO registers while the header configures UART pins.
        unsafe { bank.write_shared_device32(offset, value) }
    }
}

#[repr(C)]
pub(super) struct Edges {
    pub lock: Object,
    watched: UnsafeCell<u32>,
    events: UnsafeCell<[Events; PIN_COUNT as usize]>,
    pub bank: Bank,
}

const _: () = {
    assert!(size_of::<Edges>() == 288 && align_of::<Edges>() == 8);
    assert!(offset_of!(Edges, watched) == 8 && offset_of!(Edges, events) == 12);
    assert!(offset_of!(Edges, bank) == 240);
};

impl Edges {
    fn record(&self, pin: Pin) -> *mut Events {
        // SAFETY: Only Pin::new can create a pin, always below PIN_COUNT.
        unsafe {
            self.events
                .get()
                .cast::<Events>()
                .add(pin.number() as usize)
        }
    }

    pub fn watched(&self, _: &ServiceGuard<'_>, pin: Pin) -> bool {
        // SAFETY: Watch changes require both locks. A client can sample
        // under the service lock, and the IRQ under the simple lock.
        unsafe { *self.watched.get() & pin.bit() != 0 }
    }

    pub fn watch(&self, _: &ServiceGuard<'_>, pin: Pin, enable: bool) {
        let offset = 8 * pin.number() as usize + 4;
        let record = self.record(pin);
        // SAFETY: A successful GPIO route requires this live lock. The two
        // guards serialize the watched word, event record and control writes.
        unsafe {
            let guard = EdgeGuard::client(self.lock);
            let io = &self.bank.control;
            let flags = io.read32(offset) & !(3 << 20);
            if !enable {
                io.write_shared_device32(0x311c, pin.bit());
                *self.watched.get() &= !pin.bit();
                guard.wake(record.cast());
            }
            record.write(Events::default());
            io.write_shared_device32(offset, flags | (1 << 28) | if enable { 3 << 20 } else { 0 });
            if enable {
                *self.watched.get() |= pin.bit();
                io.write_shared_device32(0x211c, pin.bit());
            }
        }
    }

    /// Return an enrollment result, or None after consuming the record.
    pub fn collect(
        &self,
        _: &ServiceGuard<'_>,
        pin: Pin,
        wait: bool,
        deadline: u64,
        out: &mut Reply,
    ) -> Option<i32> {
        let record = self.record(pin);
        // SAFETY: The caller checked ownership and watch state under the
        // service lock. Hold the edge lock until consumption or enrollment.
        unsafe {
            let guard = EdgeGuard::client(self.lock);
            let counts = record.read();
            let event = counts.collect(wait);
            if !event.ready {
                return Some(guard.enroll(record.cast(), 2, deadline));
            }
            out.version = crate::requests::VERSION;
            out.rising = counts.rising;
            out.falling = counts.falling;
            out.edges = event.edges;
            record.write(Events::default());
        }
        None
    }
}

pub(super) unsafe extern "C" fn interrupt(_: Object, argument: Object, _: Object, _: i32) {
    // SAFETY: Setup installed the permanent edge state, lock and mapping
    // before enabling this vector. The simple lock serializes the counters
    // with collection and watch changes. Wake only after a nonempty capture.
    unsafe {
        let edges = &*argument.cast::<Edges>();
        let guard = EdgeGuard::interrupt(edges.lock);
        let mut pending = edges.bank.control.read32(0x124) & *edges.watched.get();
        while pending != 0 {
            let number = pending.trailing_zeros();
            pending &= pending - 1;
            if let Some(pin) = Pin::new(number) {
                let record = edges.record(pin);
                if (*record).capture(&mut &edges.bank, pin) {
                    guard.wake(record.cast());
                }
            }
        }
        interrupts::acknowledge(0);
    }
}
