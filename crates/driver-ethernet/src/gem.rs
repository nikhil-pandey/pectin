//! RP1 GEM and BCM54213PE policy from drivers/ethernet/{gem.hpp,eth_rp1_macb.cpp}.
#![forbid(unsafe_code)]

pub trait Mdio {
    fn lock(&self);
    fn unlock(&self);
    fn read(&self, offset: u32) -> u32;
    fn write(&self, offset: u32, value: u32);
    fn delay(&self, us: u32);
}

const READ: u32 = 2;
const MANAGEMENT: u32 = 0x34;

fn maintenance(operation: u32, phy: u32, reg: u32, data: u16) -> u32 {
    (1 << 30)
        | (operation << 28)
        | ((phy & 31) << 23)
        | ((reg & 31) << 18)
        | (2 << 16)
        | u32::from(data)
}

fn idle(bus: &impl Mdio) -> bool {
    for _ in 0..10_000 {
        if bus.read(0x08) & 4 != 0 {
            return true;
        }
        bus.delay(2);
    }
    false
}

/// Each Clause 22 access holds the MDIO lock across both idle waits.
/// Timeout before issuing the command leaves the management register alone.
pub fn access(bus: &impl Mdio, operation: u32, phy: u32, reg: u32, data: u16) -> i32 {
    bus.lock();
    let mut result = -1;
    if idle(bus) {
        bus.write(MANAGEMENT, maintenance(operation, phy, reg, data));
        if idle(bus) {
            result = if operation == READ {
                (bus.read(MANAGEMENT) & 0xffff) as i32
            } else {
                0
            };
        }
    }
    bus.unlock();
    result
}

/// A timeout returns a negative value. An undriven MDIO bus reads as all ones.
pub fn mdio_valid(value: i32) -> bool {
    value >= 0 && value != 0xffff
}

#[repr(C)]
pub struct PhySample {
    pub responding: bool,
    pub changed: bool,
    pub up: bool,
}

/// Use the second BMSR read, after the native caller has cleared the latch-low bit.
pub fn phy_sample(bmsr: i32, known: bool, was_responding: bool) -> PhySample {
    const BMSR_LINK: i32 = 0x0004;
    let responding = mdio_valid(bmsr) && bmsr != 0;
    PhySample {
        responding,
        changed: !known || responding != was_responding,
        up: responding && bmsr & BMSR_LINK != 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Mode {
    pub mbps: u32,
    pub full: bool,
}

/// A failed MDIO read preserves the previous duplex and any known speed.
pub fn negotiated(aux: i32, previous: Mode) -> Mode {
    if !mdio_valid(aux) {
        return Mode {
            mbps: if previous.mbps == 0 {
                1000
            } else {
                previous.mbps
            },
            full: previous.full,
        };
    }
    // BCM54213PE AUXSTATUS[10:8].
    let (mbps, full) = match (aux >> 8) & 7 {
        1 => (10, false),
        2 => (10, true),
        3 => (100, false),
        5 => (100, true),
        6 => (1000, false),
        _ => (1000, true),
    };
    Mode { mbps, full }
}

#[repr(C)]
pub struct LinkChange {
    pub mode: Mode,
    pub link_changed: bool,
    pub changed: bool,
}

/// A speed or duplex change reconfigures the MAC. Only carrier edges post link events.
pub fn link_change(aux: i32, previous: Mode, was_up: bool, up: bool) -> LinkChange {
    let mode = negotiated(aux, previous);
    let link_changed = up != was_up;
    LinkChange {
        mode,
        link_changed,
        changed: link_changed || mode != previous,
    }
}

pub fn configuration(link: Mode, promiscuous: bool) -> u32 {
    // 128-bit bus, two-byte RX offset, checksum offload, strip FCS,
    // multicast hash, large frames, pause control without copying pauses.
    const MDC_DIV96: u32 = 5 << 18;
    const COMMON: u32 = MDC_DIV96
        | (2 << 21)
        | (2 << 14)
        | (1 << 24)
        | (1 << 17)
        | (1 << 6)
        | (1 << 8)
        | (1 << 13)
        | (1 << 23);
    let speed = match link.mbps {
        1000 => 1 << 10,
        100 => 1,
        _ => 0,
    };
    COMMON | speed | (u32::from(link.full) << 1) | (u32::from(promiscuous) << 4)
}
