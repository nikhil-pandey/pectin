//! GEM checksum and Darwin ifnet policy from drivers/ethernet/{packets,interface}.hpp.
#![forbid(unsafe_code)]

use crate::gem::Mode;

#[repr(C)]
pub struct Checksum {
    pub flags: u32,
    pub sum: u32,
}

pub fn checksum(status: u32) -> Checksum {
    // A verified transport checksum also reports IPv4 verification to XNU.
    const IP: u32 = 0x100 | 0x200; // MBUF_CSUM_DID_IP and IP_GOOD
    const DATA: u32 = 0x400 | 0x800; // MBUF_CSUM_DID_DATA and PSEUDO_HDR
    match (status >> 22) & 3 {
        0 => Checksum { flags: 0, sum: 0 },
        1 => Checksum { flags: IP, sum: 0 },
        _ => Checksum {
            flags: IP | DATA,
            sum: 0xffff,
        },
    }
}

#[repr(i32)]
pub enum Operation {
    Delegate = 0,
    Flags = 1,
    Mtu = 2,
    Address = 3,
    Acknowledge = 4,
    Media = 5,
}

#[repr(C)]
pub struct Request {
    pub operation: Operation,
    pub pointer_offset: u32,
    pub pointer_width: u32,
}

/// Darwin 'i' group (sys/sockio.h). Match the entire command, including the
/// upper word, and leave unsupported encodings to ether_ioctl.
pub fn decode(command: u64) -> Request {
    let bytes = ((command >> 16) & 0x1fff) as u32;
    let key = command & !(0x1fff << 16);
    let operation = match (key, bytes) {
        // XNU translates extended media queries before ifnet. Also accept
        // the extended encodings handled by earlier clients.
        (0xc000_6938, 40) => {
            return Request {
                operation: Operation::Media,
                pointer_offset: 36,
                pointer_width: 4,
            };
        }
        (0xc000_6938 | 0xc000_6948, 44 | 48) => {
            return Request {
                operation: Operation::Media,
                pointer_offset: bytes - 8,
                pointer_width: 8,
            };
        }
        (0x8000_6910, 32) => Operation::Flags,
        (0x8000_6934, 32) => Operation::Mtu,
        (0x8000_693c, 32) => Operation::Address,
        // Multicast filtering is above the GEM. The PHY stays in autonegotiation.
        (0x8000_6931 | 0x8000_6932 | 0xc000_6937, 32) => Operation::Acknowledge,
        _ => Operation::Delegate,
    };
    Request {
        operation,
        pointer_offset: 0,
        pointer_width: 0,
    }
}

#[repr(C)]
pub struct FlagChange {
    pub filter: bool,
    pub engine: bool,
    pub promiscuous: bool,
    pub running: bool,
}

pub fn changes(running: bool, promiscuous: bool, flags: u16) -> FlagChange {
    let up = flags & 1 != 0;
    let all = flags & 0x100 != 0;
    FlagChange {
        filter: all != promiscuous,
        engine: up != running,
        promiscuous: all,
        running: up,
    }
}

pub fn mtu(value: u32) -> u32 {
    if (68..=1500).contains(&value) {
        value
    } else {
        0
    }
}

const AUTOMATIC: i32 = 0x20;
const DISCONNECTED: i32 = 0x22;
const FULL: i32 = 1 << 20;
const HALF: i32 = 1 << 21;
const FLOW: i32 = 1 << 22;

const fn copper(mbps: u32) -> i32 {
    0x20 | match mbps {
        1000 => 16,
        100 => 6,
        _ => 3,
    }
}

pub const CAPABILITIES: [i32; 5] = [
    AUTOMATIC,
    DISCONNECTED,
    copper(1000) | FULL | FLOW,
    copper(100) | FULL | FLOW,
    copper(10) | FULL,
];

#[repr(C)]
pub struct Media {
    pub selected: i32,
    pub mask: i32,
    pub status: i32,
    pub active: i32,
    pub count: i32,
}

#[repr(C)]
pub struct MediaReport {
    pub media: Media,
    pub copy_count: i32,
    pub result: i32,
}

/// The native adapter rejects negative counts before updating the packed record.
/// A copyout error takes precedence over E2BIG for a short destination list.
pub fn media(up: bool, link: Mode, capacity: i32) -> MediaReport {
    const AVAILABLE: i32 = CAPABILITIES.len() as i32;
    const E2BIG: i32 = 7;
    let negotiated = copper(link.mbps) | if link.full { FULL | FLOW } else { HALF };
    MediaReport {
        media: Media {
            selected: AUTOMATIC,
            mask: 0,
            status: if up { 3 } else { 1 },
            active: if up { negotiated } else { DISCONNECTED },
            count: AVAILABLE,
        },
        copy_count: capacity.min(AVAILABLE),
        result: if capacity > 0 && capacity < AVAILABLE {
            E2BIG
        } else {
            0
        },
    }
}
