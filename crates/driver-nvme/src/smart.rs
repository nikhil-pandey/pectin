//! NVMeSMARTLib request and sampling policy from drivers/storage/nvme/smart.hpp.
#![forbid(unsafe_code)]

use crate::identify::Report;

const HEALTH_SIZE: u32 = 512;
const IDENTIFY_SIZE: u32 = 4096;

#[repr(u32)]
pub enum Read {
    Health,
    Warning,
    Controller,
    FirstNamespace,
    BadArgument,
    Unsupported,
}

#[repr(C)]
pub struct Request {
    pub destination: u64,
    pub size: u32,
    pub read: Read,
}

impl Request {
    fn empty(read: Read) -> Self {
        Self {
            destination: 0,
            size: 0,
            read,
        }
    }
}

pub fn decode(
    selector: u32,
    scalar_count: u32,
    scalar: Option<impl FnOnce() -> u64>,
    input_size: u32,
    input: Option<Report<impl Fn(usize) -> u8>>,
    output_count: u32,
    has_output: bool,
) -> Request {
    let bad = Request::empty(Read::BadArgument);
    let unsupported = Request::empty(Read::Unsupported);
    if selector == 18 {
        if scalar_count != 0 || input_size != 0 || output_count != 1 || !has_output {
            return bad;
        }
        return Request::empty(Read::Warning);
    }
    if output_count != 0 {
        return bad;
    }
    if selector == 0 {
        let Some(scalar) = scalar else { return bad };
        if scalar_count != 1 || input_size != 0 {
            return bad;
        }
        return Request {
            destination: scalar(),
            size: HEALTH_SIZE,
            read: Read::Health,
        };
    }
    if selector != 1 && selector != 5 {
        return unsupported;
    }
    let Some(input) = input else { return bad };
    if scalar_count != 0 || input_size != if selector == 1 { 12 } else { 16 } {
        return bad;
    }
    // The destination remains an opaque user address for the native copyout.
    let destination = u64::from_le_bytes(input.little(0));
    let id = u32::from_le_bytes(input.little(8));
    if selector == 1 {
        let read = match id {
            0 => Read::Controller,
            1 => Read::FirstNamespace,
            _ => return unsupported,
        };
        return Request {
            destination,
            size: IDENTIFY_SIZE,
            read,
        };
    }
    if id != 2 {
        return unsupported;
    }
    let numd = u32::from_le_bytes(input.little(12));
    if numd >= HEALTH_SIZE / 4 {
        return bad;
    }
    Request {
        destination,
        size: (numd + 1) * 4,
        read: Read::Health,
    }
}

pub fn sample_due(now: u64, next_us: &mut u64) -> bool {
    if now < *next_us {
        return false;
    }
    // A failed fetch also defers the next attempt.
    *next_us = now.wrapping_add(30_000_000);
    true
}
