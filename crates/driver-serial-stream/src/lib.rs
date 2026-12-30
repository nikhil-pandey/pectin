//! IOSerialStreamSync and IORS232SerialStreamSync values shared by the PL011
//! and Bluetooth ports. See drivers/serial/{stream,line}.hpp at 1fdde29.
#![no_std]
#![forbid(unsafe_code)]

/// The low two bits encode the payload type (void, byte or long).
pub mod event {
    const BYTE: u32 = 1;
    const LONG: u32 = 3;

    pub const END_OF_QUEUE: u32 = 0;
    pub const ACTIVE: u32 = (1 << 2) | BYTE;
    pub const TX_SIZE: u32 = (2 << 2) | LONG;
    pub const RX_SIZE: u32 = (3 << 2) | LONG;
    pub const TX_AVAILABLE: u32 = (8 << 2) | LONG;
    pub const RX_AVAILABLE: u32 = (9 << 2) | LONG;
    pub const TX_FLUSH: u32 = 10 << 2;
    pub const RX_FLUSH: u32 = (11 << 2) | LONG;
    pub const DATA_RATE: u32 = (12 << 2) | LONG;
    pub const RX_DATA_RATE: u32 = (13 << 2) | LONG;
    pub const DATA_SIZE: u32 = (14 << 2) | LONG;
    pub const RX_DATA_SIZE: u32 = (15 << 2) | LONG;
    pub const DATA_INTEGRITY: u32 = (16 << 2) | LONG;
    pub const RX_DATA_INTEGRITY: u32 = (17 << 2) | LONG;
    pub const DELAY: u32 = (18 << 2) | LONG;
    pub const DATA_LATENCY: u32 = (19 << 2) | LONG;
    pub const FLOW_CONTROL: u32 = (20 << 2) | LONG;
    pub const VALID_DATA_BYTE: u32 = (21 << 2) | BYTE;
    pub const FRAMING_ERROR: u32 = 23 << 2;
    pub const INTEGRITY_ERROR: u32 = 24 << 2;
    pub const HARDWARE_OVERRUN: u32 = 26 << 2;
    pub const XOFF: u32 = (58 << 2) | BYTE;
    pub const XON: u32 = (59 << 2) | BYTE;
    pub const STOP_BITS: u32 = (60 << 2) | LONG;
    pub const RX_STOP_BITS: u32 = (61 << 2) | LONG;
    pub const LINE_BREAK: u32 = (62 << 2) | BYTE;
}

pub mod state {
    pub const ACQUIRED: u32 = 0x8000_0000;
    pub const ACTIVE: u32 = 0x4000_0000;
    pub const TX_ENABLE: u32 = 0x2000_0000;
    pub const TX_BUSY: u32 = 0x1000_0000;
    pub const TX_EVENT: u32 = 0x0800_0000;
    pub const TX_EMPTY: u32 = 0x0400_0000;
    pub const TX_LOW: u32 = 0x0200_0000;
    pub const TX_HIGH: u32 = 0x0100_0000;
    pub const TX_FULL: u32 = 0x0080_0000;
    pub const RX_ENABLE: u32 = 0x0040_0000;
    pub const RX_EVENT: u32 = 0x0010_0000;
    pub const RX_EMPTY: u32 = 0x0008_0000;
    pub const RX_HIGH: u32 = 0x0002_0000;
    pub const RX_FULL: u32 = 0x0001_0000;
    pub const DTR: u32 = 0x02;
    pub const RTS: u32 = 0x04;
    pub const CTS: u32 = 0x20;
    pub const CARRIER: u32 = 0x40;
    pub const DSR: u32 = 0x100;
}
