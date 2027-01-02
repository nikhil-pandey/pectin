//! RP1 Bank 0 claims and register sequences from drivers/gpio/pins.hpp at 8e46d352.
#![forbid(unsafe_code)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

pub const PIN_COUNT: u32 = 28;
pub const PULL_UP: u32 = 1;
pub const PULL_DOWN: u32 = 2;
const PAD_DISABLE: u32 = 128;
const CLEAR_EDGES: u32 = 1 << 28;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SavedPin {
    control: u32,
    pad: u32,
    enabled: bool,
    high: bool,
}

/// The driver lends these fields under its service lock. Client pointers
/// are opaque identities, only compared and stored in the native owner slots.
#[repr(C)]
#[derive(Default)]
pub struct Claims {
    pub reserved: u32,
    pub used: u32,
    outputs: u32,
    owner: [*mut c_void; PIN_COUNT as usize],
    saved: [SavedPin; PIN_COUNT as usize],
}

const _: () = {
    assert!(size_of::<SavedPin>() == 12 && align_of::<SavedPin>() == 4);
    assert!(offset_of!(SavedPin, control) == 0 && offset_of!(SavedPin, pad) == 4);
    assert!(offset_of!(SavedPin, enabled) == 8 && offset_of!(SavedPin, high) == 9);
    assert!(size_of::<Claims>() == 576 && align_of::<Claims>() == 8);
    assert!(offset_of!(Claims, reserved) == 0 && offset_of!(Claims, used) == 4);
    assert!(offset_of!(Claims, outputs) == 8 && offset_of!(Claims, owner) == 16);
    assert!(offset_of!(Claims, saved) == 240);
};

pub enum Region {
    Control,
    Pads,
    Rio,
}

/// Only this module can form a register. All offsets are word aligned.
pub struct Register(Region, u32);

impl Register {
    pub fn address(self) -> (Region, u32) {
        (self.0, self.1)
    }
}

pub trait Registers {
    fn read(&self, register: Register) -> u32;
    fn write(&mut self, register: Register, value: u32);
}

#[derive(Clone, Copy)]
pub struct Pin(u32);

impl Pin {
    pub fn new(number: u32) -> Option<Self> {
        (number < PIN_COUNT).then_some(Self(number))
    }

    pub(super) fn bit(self) -> u32 {
        1 << self.0
    }

    pub fn number(self) -> u32 {
        self.0
    }

    fn control(self) -> Register {
        Register(Region::Control, 8 * self.0 + 4)
    }

    fn pad(self) -> Register {
        Register(Region::Pads, 4 * self.0 + 4)
    }

    fn save(self, io: &impl Registers) -> SavedPin {
        SavedPin {
            control: io.read(self.control()),
            pad: io.read(self.pad()),
            enabled: io.read(Register(Region::Rio, 4)) & self.bit() != 0,
            high: io.read(Register(Region::Rio, 0)) & self.bit() != 0,
        }
    }

    pub fn available(self, io: &impl Registers) -> bool {
        let saved = self.save(io);
        matches!(saved.control & 31, 31 | 5)
            && saved.control & 0xfff0_0000 == 0
            && !saved.enabled
            && io.read(Register(Region::Control, 0x11c)) & self.bit() == 0
    }

    // SET and CLR aliases leave concurrent writes to other pins intact.
    pub(super) fn set(self, io: &mut impl Registers, high: bool) {
        io.write(
            Register(Region::Rio, if high { 0x2000 } else { 0x3000 }),
            self.bit(),
        );
    }

    fn drive(self, io: &mut impl Registers, enabled: bool) {
        io.write(
            Register(Region::Rio, if enabled { 0x2004 } else { 0x3004 }),
            self.bit(),
        );
    }

    pub fn edges(self, io: &impl Registers) -> u32 {
        (io.read(Register(Region::Control, 8 * self.0)) >> 20) & 3
    }

    pub fn clear(self, io: &mut impl Registers) {
        let control = io.read(self.control());
        io.write(self.control(), control | CLEAR_EDGES);
    }

    fn restore(self, io: &mut impl Registers, saved: SavedPin) {
        io.write(self.pad(), saved.pad | PAD_DISABLE);
        self.drive(io, false);
        self.set(io, saved.high);
        io.write(self.control(), saved.control | CLEAR_EDGES);
        self.drive(io, saved.enabled);
        io.write(self.pad(), saved.pad);
    }

    /// Gate the pad until the latch, function and drive state agree.
    pub fn mux(
        self,
        io: &mut impl Registers,
        function: u32,
        bias: u32,
        output: Option<bool>,
        fast: bool,
    ) {
        let pad = io.read(self.pad());
        io.write(self.pad(), pad | PAD_DISABLE);
        self.drive(io, false);
        if let Some(high) = output {
            self.set(io, high);
        }
        let control = io.read(self.control());
        io.write(self.control(), (control & 0xfe0) | function | CLEAR_EDGES);
        if output.is_some() {
            self.drive(io, true);
        }
        let pull = match bias {
            PULL_UP => 8,
            PULL_DOWN => 4,
            _ => 0,
        };
        io.write(
            self.pad(),
            (pad & !0x8c) | 64 | pull | if fast { 0x31 } else { 0 },
        );
    }
}

impl Claims {
    pub fn owns(&self, pin: Pin, client: *mut c_void) -> bool {
        self.owner.get(pin.number() as usize) == Some(&client)
    }

    pub fn output(&self, pin: Pin) -> bool {
        self.outputs & pin.bit() != 0
    }

    pub fn claim(
        &mut self,
        io: &mut impl Registers,
        number: u32,
        client: *mut c_void,
        bias: u32,
        output: Option<bool>,
    ) -> bool {
        let Some(pin) = Pin::new(number) else {
            return false;
        };
        if client.is_null() || (self.reserved | self.used) & pin.bit() != 0 || !pin.available(io) {
            return false;
        }
        let index = number as usize;
        self.owner[index] = client;
        self.used |= pin.bit();
        // Save a fresh sample after ownership changes, as in the native driver.
        self.saved[index] = pin.save(io);
        if output.is_some() {
            self.outputs |= pin.bit();
        }
        pin.mux(io, 5, bias, output, false);
        pin.clear(io);
        true
    }

    pub fn release(&mut self, io: &mut impl Registers, number: u32, client: *mut c_void) {
        let Some(pin) = Pin::new(number) else { return };
        let index = number as usize;
        if client.is_null() || self.owner[index] != client {
            return;
        }
        pin.restore(io, self.saved[index]);
        self.used &= !pin.bit();
        self.outputs &= !pin.bit();
        self.owner[index] = core::ptr::null_mut();
    }
}
