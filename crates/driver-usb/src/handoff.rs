//! Probe and bounded controller handoff from drivers/usb/xhci_handoff.hpp at 0f46335.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub enum Register {
    CapLength,
    HcsParams1,
    RuntimeOffset,
    BusConfig0,
    BusConfig1,
    TxThreshold,
    GlobalControl,
    UserControl1,
    SynopsysId,
    PipeControl0,
    Command,
    Status,
}

impl Register {
    pub fn offset(self, operational: u32) -> u32 {
        match self {
            Self::CapLength => 0,
            Self::HcsParams1 => 4,
            Self::RuntimeOffset => 0x18,
            Self::BusConfig0 => 0xc100,
            Self::BusConfig1 => 0xc104,
            Self::TxThreshold => 0xc108,
            Self::GlobalControl => 0xc110,
            Self::UserControl1 => 0xc11c,
            Self::SynopsysId => 0xc120,
            Self::PipeControl0 => 0xc2c0,
            Self::Command => operational,
            Self::Status => operational.wrapping_add(4),
        }
    }
}

use Register::*;

pub trait Registers {
    fn read(&self, register: Register) -> u32;
    fn write(&self, register: Register, value: u32);
}

// xHCI 1.1 section 5.3. MaxIntrs limits the RP1 sources to route.
#[repr(C)]
#[derive(Default)]
pub struct Capabilities {
    pub operational: u32,
    pub version: u32,
    pub synopsys: u32,
    pub runtime: u32,
    pub interrupters: u32,
}

pub fn valid(operational: u32, version: u32) -> bool {
    (0x20..=0x80).contains(&operational) && version != 0 && version != 0xffff
}

pub fn dwc3(synopsys: u32) -> bool {
    matches!(synopsys >> 16, 0x5533 | 0x3331)
}

// RP1 device tree snps,* properties. Absent fields leave the reset values intact.
#[repr(C)]
pub struct Tuning {
    pub pipe_limit: u8,
    pub tx_burst: u8,
    pub tx_packets: u8,
    pub rx_detect_p3_off: bool,
    pub nak_fs: bool,
    pub park_ss: bool,
    pub park_hs: bool,
    pub park_fsls: bool,
}

pub fn probe(io: &impl Registers, tuning: Tuning) -> Capabilities {
    let first = io.read(CapLength);
    let mut caps = Capabilities {
        operational: first & 255,
        version: first >> 16,
        ..Capabilities::default()
    };
    if !valid(caps.operational, caps.version) {
        return caps;
    }

    // DWC3 retains its global block across the xHCI reset.
    caps.synopsys = io.read(SynopsysId);
    if dwc3(caps.synopsys) {
        configure(io, caps.synopsys, tuning);
    }
    caps.runtime = io.read(RuntimeOffset) & !31;
    caps.interrupters = (io.read(HcsParams1) >> 8) & 0x7ff;
    caps
}

fn configure(io: &impl Registers, synopsys: u32, tuning: Tuning) {
    let set = |reg, mask: u32, bits| io.write(reg, (io.read(reg) & !mask) | bits);
    let usb31 = synopsys >> 16 == 0x3331;
    set(GlobalControl, 3 << 12, 1 << 12); // GCTL: host port
    set(BusConfig0, 255, 0x0e); // GSBUSCFG0: INCR4/8/16 bursts

    // GSBUSCFG1 holds the number of AXI transfers in flight, minus one.
    if (1..=16).contains(&tuning.pipe_limit) {
        set(BusConfig1, 15 << 8, u32::from(tuning.pipe_limit - 1) << 8);
    }
    if tuning.rx_detect_p3_off {
        set(PipeControl0, 1 << 28, 1 << 28);
    }

    // GUCTL1 park mode and FS/LS periodic NAK fields arrived in 2.50a.
    if usb31 || synopsys & 0xffff >= 0x250a {
        let bits = (u32::from(tuning.nak_fs) << 19)
            | (u32::from(tuning.park_ss) << 17)
            | (u32::from(tuning.park_hs) << 16)
            | (u32::from(tuning.park_fsls) << 15);
        if bits != 0 {
            set(UserControl1, bits, bits);
        }
    }

    // GTXTHRCFG starts a transmit burst once this many packets are ready.
    let (count_mask, burst_mask, select, packets) = if usb31 {
        (31, 31, 26, 21)
    } else {
        (15, 255, 29, 24)
    };
    let count = u32::from(tuning.tx_packets);
    let burst = u32::from(tuning.tx_burst);
    if count != 0 && burst != 0 && count <= count_mask && burst <= burst_mask {
        set(
            TxThreshold,
            (1 << select) | (count_mask << packets) | (burst_mask << 16),
            (1 << select) | (count << packets) | (burst << 16),
        );
    }
}

fn wait(attempts: u32, interval: u32, delay: &impl Fn(u32), ready: impl Fn() -> bool) -> bool {
    for _ in 0..attempts {
        if ready() {
            return true;
        }
        delay(interval);
    }
    false
}

// xHCI 5.4.1 requires a halted controller before reset.
pub fn prepare_handoff(io: &impl Registers, delay: impl Fn(u32)) -> bool {
    const RUN: u32 = 1;
    const RESET: u32 = 2;
    const INTERRUPTS: u32 = 4;
    const SYSTEM_ERROR_ENABLE: u32 = 1 << 3;
    const WRAP_EVENT_ENABLE: u32 = 1 << 10;
    const HALTED: u32 = 1;
    const NOT_READY: u32 = 1 << 11;

    let previous = io.read(Command);
    if previous == u32::MAX || previous & RESET != 0 || io.read(Status) & NOT_READY != 0 {
        return false;
    }
    io.write(
        Command,
        previous & !(RUN | INTERRUPTS | SYSTEM_ERROR_ENABLE | WRAP_EVENT_ENABLE),
    );
    let halted = || io.read(Status) & (NOT_READY | HALTED) == HALTED;
    if !wait(200, 100, &delay, halted) {
        return false;
    }
    io.write(Command, RESET);
    wait(500, 1000, &delay, || {
        io.read(Command) & RESET == 0 && halted()
    })
}
