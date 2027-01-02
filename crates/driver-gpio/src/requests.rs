//! Request checks and controller inventory from drivers/gpio/requests.hpp and header.cpp.
#![forbid(unsafe_code)]

use crate::pins::{PIN_COUNT, PULL_DOWN};

// Operation numbers and limits in RP1IO.h and pins.hpp.
const INVENTORY: u32 = 0;
const CLAIM: u32 = 1;
const WRITE: u32 = 3;
const EDGES: u32 = 5;
const I2C_TRANSFER: u32 = 6;
const SPI_TRANSFER: u32 = 7;
const WATCH: u32 = 8;
const VERSION: u32 = 1;
const MAX_BYTES: u32 = 256;
const OUTPUT: u32 = 1;

const GPIO: u8 = 0;
const I2C: u8 = 1;
const SPI: u8 = 2;

/// The open service exposes only its own fields in an RP1 inventory reply.
#[repr(C)]
#[derive(Default)]
pub struct Inventory {
    pub reserved: u32,
    pub claimed: u32,
    pub i2c_hz: u32,
    pub spi_mask: u32,
    pub interrupts: u32,
}

pub fn inventory(
    port: u8,
    reserved: u32,
    claimed: u32,
    enabled: u32,
    i2c_hz: u32,
    spi_hz: [u32; 2],
) -> Inventory {
    let mut result = Inventory::default();
    match port {
        GPIO => {
            result.reserved = reserved;
            result.claimed = claimed;
            result.interrupts = enabled & 1;
        }
        I2C => result.i2c_hz = i2c_hz,
        SPI => {
            result.spi_mask = u32::from(spi_hz[0] != 0) | (u32::from(spi_hz[1] != 0) << 1);
        }
        _ => {}
    }
    result
}

pub fn accepts(port: u8, op: u32) -> bool {
    if op == INVENTORY {
        return true;
    }
    match port {
        I2C => op == I2C_TRANSFER,
        SPI => op == SPI_TRANSFER,
        _ => op == WATCH || (CLAIM..=EDGES).contains(&op),
    }
}

// Looking up the inventory is public. Pin access requires a local user or root.
pub fn permits(op: u32, local_user: bool, uid: u32) -> bool {
    op == INVENTORY || local_user || uid == 0
}

/// The ten words before RP1Request::bytes. Validation never reads the payload.
#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct RequestHeader {
    pub version: u32,
    pub target: u32,
    pub direction: u32,
    pub bias: u32,
    pub level: u32,
    pub mode: u32,
    pub hz: u32,
    pub write_count: u32,
    pub read_count: u32,
    pub timeout_ms: u32,
}

pub fn valid(op: u32, r: &RequestHeader) -> bool {
    if r.timeout_ms != 0 && (op != EDGES || r.timeout_ms > 1000) {
        return false;
    }
    if r.version != VERSION || r.write_count > MAX_BYTES || r.read_count > MAX_BYTES {
        return false;
    }
    if op == I2C_TRANSFER {
        return (8..0x78).contains(&r.target)
            && (r.write_count != 0 || r.read_count != 0)
            && (r.mode | r.hz | r.direction | r.bias | r.level) == 0;
    }
    if op == SPI_TRANSFER {
        return r.target <= 1
            && r.mode < 4
            && r.hz != 0
            && r.read_count == r.write_count
            && r.write_count != 0
            && (r.direction | r.bias | r.level) == 0;
    }
    if (r.write_count | r.read_count | r.hz | r.mode) != 0
        || r.target >= PIN_COUNT
        || r.direction > OUTPUT
        || r.bias > PULL_DOWN
        || r.level > 1
    {
        return false;
    }
    match op {
        WATCH => (r.direction | r.bias) == 0,
        CLAIM if r.direction == OUTPUT => r.bias == 0,
        CLAIM => r.level == 0,
        _ => {
            op <= EDGES
                && (r.direction | r.bias) == 0
                && (op == WRITE || r.level == 0)
                && (op != INVENTORY || r.target == 0)
        }
    }
}
