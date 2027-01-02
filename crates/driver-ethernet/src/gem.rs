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
const WRITE: u32 = 1;
const MANAGEMENT: u32 = 0x34;
const BMCR: u32 = 0;
const BMSR: u32 = 1;
const ADVERTISE: u32 = 4;
const LINK_PARTNER: u32 = 5;
const CTRL1000: u32 = 9;
const STAT1000: u32 = 10;
const MMD_CTRL: u32 = 13;
const MMD_DATA: u32 = 14;
const AUX_CTL: u32 = 0x18;
const AUX_STATUS: u32 = 0x19;
const SHADOW: u32 = 0x1c;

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
fn mdio_valid(value: i32) -> bool {
    value >= 0 && value != 0xffff
}

#[repr(C)]
pub struct Probe {
    pub address: u32,
    pub id: u32,
    pub responding: bool,
}

// Try the Pi 5 first, then the CM5 IO Board. Both ID registers must
// respond to the same probe. Keep the initial address after a timeout.
pub fn probe(bus: &impl Mdio, initial: u32) -> Probe {
    for _ in 0..100 {
        for address in [1, 0] {
            let high = access(bus, READ, address, 2, 0);
            let low = access(bus, READ, address, 3, 0);
            if mdio_valid(high) && mdio_valid(low) && (high | low) != 0 {
                return Probe {
                    address,
                    id: ((high as u32) << 16) | low as u32,
                    responding: true,
                };
            }
        }
        bus.delay(2_000);
    }
    Probe {
        address: initial,
        id: u32::MAX,
        responding: false,
    }
}

#[repr(C)]
pub struct Setup {
    pub previous: u16,
    pub restarted: u16,
    pub advertised: u16,
    pub ctrl1000: u16,
    pub misc: u16,
    pub clock: u16,
    pub rx_skew: bool,
    pub tx_delay: bool,
}

/// BCM54213PE setup from eth_rp1_macb.cpp at b7a753e. As in the driver's
/// Linux-derived sequence, failed writes do not suppress later accesses.
pub fn configure(bus: &impl Mdio, address: u32) -> Setup {
    const MISC_READ: u16 = 0x7007;
    const CLOCK_SELECT: u16 = 3 << 10;
    const RX_SKEW: u16 = 0x0100;
    const TX_DELAY: u16 = 0x0200;
    let read = |reg| access(bus, READ, address, reg, 0);
    let write = |reg, data| {
        access(bus, WRITE, address, reg, data);
    };

    // RGMII internal RX and TX delays use distinct shadow selectors.
    write(AUX_CTL, MISC_READ);
    let misc = read(AUX_CTL);
    if mdio_valid(misc) {
        write(AUX_CTL, 0x8000 | 7 | misc as u16 | RX_SKEW);
    }
    write(SHADOW, CLOCK_SELECT);
    let clock = read(SHADOW);
    if mdio_valid(clock) {
        write(
            SHADOW,
            0x8000 | CLOCK_SELECT | (clock as u16 & 0x3ff) | TX_DELAY,
        );
    }

    // Disable EEE advertisement at MMD 7.60.
    write(MMD_CTRL, 7);
    write(MMD_DATA, 60);
    write(MMD_CTRL, 0x4007);
    write(MMD_DATA, 0);

    // Advertise 10/100/1000 and pause. Clear power-down and isolate,
    // enable autonegotiation and request restart.
    write(ADVERTISE, 0x0de1);
    let gigabit = read(CTRL1000);
    let preserved = if mdio_valid(gigabit) {
        gigabit as u16 & !0x0300
    } else {
        0
    };
    write(CTRL1000, preserved | 0x0300);
    let previous = read(BMCR);
    let control = if mdio_valid(previous) {
        previous as u16
    } else {
        0
    };
    let restarted = (control & !(0x0800 | 0x0400)) | 0x1000 | 0x0200;
    write(BMCR, restarted);

    // Match the native log's readback sequence, including both shadow writes.
    write(AUX_CTL, MISC_READ);
    let misc = read(AUX_CTL) as u16;
    write(SHADOW, CLOCK_SELECT);
    let clock = read(SHADOW) as u16 & 0x03ff;
    Setup {
        previous: previous as u16,
        restarted,
        advertised: read(ADVERTISE) as u16,
        ctrl1000: read(CTRL1000) as u16,
        misc,
        clock,
        rx_skew: misc & RX_SKEW != 0,
        tx_delay: clock & TX_DELAY != 0,
    }
}

struct PhySample {
    responding: bool,
    changed: bool,
    up: bool,
}

/// Use the second BMSR read, after clearing the latch-low bit.
fn phy_sample(bmsr: i32, known: bool, was_responding: bool) -> PhySample {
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
fn negotiated(aux: i32, previous: Mode) -> Mode {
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

struct LinkChange {
    mode: Mode,
    link_changed: bool,
    changed: bool,
}

/// A speed or duplex change reconfigures the MAC. Only carrier edges post link events.
fn link_change(aux: i32, previous: Mode, was_up: bool, up: bool) -> LinkChange {
    let mode = negotiated(aux, previous);
    let link_changed = up != was_up;
    LinkChange {
        mode,
        link_changed,
        changed: link_changed || mode != previous,
    }
}

#[repr(C)]
pub struct State {
    pub mode: Mode,
    pub known: bool,
    pub responding: bool,
    pub up: bool,
}

pub trait Link {
    fn response(&self, responding: bool, bmsr: u16);
    fn publish(&self, mode: Mode, up: bool);
    fn promiscuous(&self) -> bool;
    fn apply(&self, config: u32, up: bool, speed_mbps: u32);
    fn reserve_log(&self) -> bool;
    fn log(&self, bmsr: u16, aux: u16, partner: u16, gigabit: u16);
    fn event(&self, up: bool);
    fn initial(&self, status: u16, done: bool);
}

pub fn poll(bus: &impl Mdio, link: &impl Link, address: u32, previous: State, worker: bool) {
    let read = |reg| access(bus, READ, address, reg, 0);
    if worker || previous.responding {
        read(BMSR);
        let bmsr = read(BMSR);
        let sample = phy_sample(bmsr, previous.known, previous.responding);
        if sample.changed {
            link.response(sample.responding, bmsr as u16);
        }
        let when_up = |reg| if sample.up { read(reg) } else { -1 };
        let aux = when_up(AUX_STATUS);
        let change = link_change(aux, previous.mode, previous.up, sample.up);
        link.publish(change.mode, sample.up);
        if change.changed {
            link.apply(
                configuration(change.mode, link.promiscuous()),
                sample.up,
                change.mode.mbps,
            );
            if worker && link.reserve_log() {
                link.log(
                    bmsr as u16,
                    aux as u16,
                    when_up(LINK_PARTNER) as u16,
                    when_up(STAT1000) as u16,
                );
            }
            if change.link_changed {
                link.event(sample.up);
            }
        }
    }
    if !worker {
        let status = read(BMSR);
        link.initial(status as u16, mdio_valid(status) && status & 0x20 != 0);
    }
}

pub fn baud_rate(up: bool, speed_mbps: u32) -> u64 {
    if up {
        u64::from(speed_mbps) * 1_000_000
    } else {
        0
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

#[cfg(test)]
mod tests;
