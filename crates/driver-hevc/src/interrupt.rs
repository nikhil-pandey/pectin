//! BCM2712 HEVC phase interrupts from drivers/video/hevc_engine.cpp at a53dcd85.
#![forbid(unsafe_code)]

use core::mem::{align_of, offset_of, size_of};

const ENABLED: u32 = 0x44;
const LATCH: u32 = 0x11;
const ENTROPY: u32 = 0x45;

pub trait Bus {
    fn read(&self) -> u32;
    fn write(&self, value: u32);
    fn sample_entropy(&self);
}

// Exact C0 startup word, then the two-way mask test. Keep both reads
// in each pair and leave the line masked even if enabling failed.
pub fn initialize(bus: &impl Bus) -> bool {
    if bus.read() != 0x444444 || bus.read() != 0x444444 {
        return false;
    }
    bus.write(0);
    if bus.read() != 0 || bus.read() != 0 {
        return false;
    }
    bus.write(ENABLED);
    let on = bus.read();
    bus.write(0);
    on == ENABLED && bus.read() == 0
}

// The native owner keeps this record at a fixed address for the lifetime
// of the decoder. The address of pending is the kernel's wait event.
#[repr(C)]
pub struct Interrupt {
    wanted: u32,
    triggered: bool,
    pending: bool,
    broken: bool,
    value: u32,
}

const _: () = {
    assert!(size_of::<Interrupt>() == 12 && align_of::<Interrupt>() == 4);
    assert!(offset_of!(Interrupt, wanted) == 0 && offset_of!(Interrupt, triggered) == 4);
    assert!(offset_of!(Interrupt, pending) == 5 && offset_of!(Interrupt, broken) == 6);
    assert!(offset_of!(Interrupt, value) == 8);
};

impl Interrupt {
    pub fn arm(&mut self, bus: &impl Bus, wanted: u32) -> bool {
        if self.broken || self.pending || self.triggered || self.wanted != 0 || bus.read() != 0 {
            return false;
        }
        bus.write(ENABLED);
        if bus.read() != ENABLED {
            bus.write(0);
            return false;
        }
        self.wanted = wanted;
        self.triggered = true;
        true
    }

    pub fn acknowledge(&mut self, bus: &impl Bus, own_source: bool) {
        let value = bus.read();
        // Only clear our latches. Any other bit, a repeated interrupt or an
        // unexpected source is fatal for the remainder of this boot.
        bus.write(value & LATCH);
        if bus.read() != 0
            || !own_source
            || self.pending
            || !self.triggered
            || self.wanted == 0
            || value != self.wanted
        {
            self.broken = true;
        }
        if !self.broken && self.wanted == ENTROPY {
            bus.sample_entropy();
        }
        self.value = value;
        self.triggered = false;
        self.wanted = 0;
        self.pending = true;
    }

    pub fn finish(&mut self, bus: &impl Bus, wanted: u32) -> bool {
        // A late wake-up is harmless. Only a missing interrupt times out.
        if !self.pending {
            bus.write(0);
            self.broken = true;
            self.wanted = 0;
            return false;
        }
        self.pending = false;
        !self.broken && self.value == wanted
    }
}
