//! RP1 GEM and BCM54213PE policy from drivers/ethernet/gem.hpp.
#![forbid(unsafe_code)]

/// Clause 22 command. The native driver holds the MDIO lock across both idle waits.
pub fn maintenance(operation: u32, phy: u32, reg: u32, data: u16) -> u32 {
    (1 << 30)
        | (operation << 28)
        | ((phy & 31) << 23)
        | ((reg & 31) << 18)
        | (2 << 16)
        | u32::from(data)
}

#[repr(C)]
pub struct Mode {
    pub mbps: u32,
    pub full: bool,
}

/// A failed MDIO read preserves the previous duplex and any known speed.
pub fn negotiated(aux: i32, previous: Mode) -> Mode {
    if aux < 0 || aux == 0xffff {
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
