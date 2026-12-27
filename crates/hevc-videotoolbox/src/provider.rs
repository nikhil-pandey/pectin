//! VideoToolbox registration, session and pixel format policy. The SDK values
//! used here are checked in media/hevc/src/provider_spi.c.
#![forbid(unsafe_code)]

use crate::engine_client::{ASYNCHRONOUS, HIDDEN, IN_TIME, RESET, Status};
use crate::software::{MALFUNCTION, Time};

pub(crate) const PROPERTY_NOT_SUPPORTED: i32 = -12900;
pub(crate) const PARAMETER: i32 = -12902;
pub(crate) const INVALID_SESSION: i32 = -12903;
pub(crate) const ALLOCATION_FAILED: i32 = -12904;
pub(crate) const BAD_DATA: i32 = -12909;
pub(crate) const UNSUPPORTED: i32 = -12910;
const REFERENCE_MISSING: i32 = -17694;

pub(crate) const HVC1: u32 = u32::from_be_bytes(*b"hvc1");
pub(crate) const HEV1: u32 = u32::from_be_bytes(*b"hev1");
pub(crate) const DVHE: u32 = u32::from_be_bytes(*b"dvhe");

// PQ video under hev1 is queried as dvhe. Real Dolby Vision is rejected
// when the session starts. Apple already provides its own hvc1 decoder.
pub(crate) fn supports(codec: u32, software: bool) -> bool {
    matches!(codec, HEV1 | DVHE) || (!software && codec == HVC1)
}

pub(crate) fn status_of(status: Status) -> i32 {
    match status {
        Status::Ok | Status::Skipped => 0,
        Status::NoReference | Status::Leading => REFERENCE_MISSING,
        Status::Unsupported => UNSUPPORTED,
        Status::Dead => MALFUNCTION,
        Status::Damaged | Status::TakenOver => BAD_DATA,
    }
}

pub(crate) fn software_status(status: i32) -> Status {
    match status {
        0 => Status::Ok,
        REFERENCE_MISSING => Status::NoReference,
        MALFUNCTION | INVALID_SESSION => Status::Dead,
        _ => Status::Damaged,
    }
}

pub(crate) const ASYNC_INFO: u32 = 1;
const DROPPED: u32 = 2;
const SKIPPED_LEADING: u32 = 8;

pub(crate) fn output_flags(status: Status, asynchronous: bool) -> u32 {
    let flags = if asynchronous { ASYNC_INFO } else { 0 };
    match status {
        Status::Skipped => flags | DROPPED,
        Status::Leading | Status::NoReference => flags | DROPPED | SKIPPED_LEADING,
        _ => flags,
    }
}

pub(crate) fn decode_flags(flags: u32, reset: bool) -> u32 {
    const ENABLE_ASYNC: u32 = 1;
    const DO_NOT_OUTPUT: u32 = 2;
    const REAL_TIME: u32 = 4;
    let mut engine = if reset { RESET } else { 0 };
    if flags & ENABLE_ASYNC != 0 {
        engine |= ASYNCHRONOUS;
    }
    if flags & DO_NOT_OUTPUT != 0 {
        engine |= HIDDEN;
    }
    if flags & REAL_TIME != 0 {
        engine |= IN_TIME;
    }
    engine
}

pub(crate) fn shown(time: Time) -> i64 {
    const VALID: u32 = 1;
    const IMPLIED: u32 = 4 | 8 | 16;
    if time.flags & (VALID | IMPLIED) == VALID && time.scale > 0 {
        (time.value as f64 * 1e6 / f64::from(time.scale)) as i64
    } else {
        i64::MIN
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Pixels {
    pub format: u32,
    pub width: u32,
    pub height: u32,
}

impl Pixels {
    pub fn new(depth: u32, full_range: u32, width: u32, height: u32) -> Self {
        let code = match (depth == 8, full_range != 0) {
            (true, false) => *b"420v",
            (true, true) => *b"420f",
            (false, false) => *b"x420",
            (false, true) => *b"xf20",
        };
        Self {
            format: u32::from_be_bytes(code),
            width,
            height,
        }
    }
}

// Apple's decoder ignores left and top cropping. Ask it for the whole frame,
// then copy visible rows of luma and interleaved chroma to the client's pool.
pub(crate) struct Crop {
    pub pixels: Pixels,
    pub left: u32,
    pub top: u32,
    pub depth: u32,
}

impl Crop {
    pub fn needed(&self) -> bool {
        self.depth != 0 && (self.left != 0 || self.top != 0)
    }

    pub fn fits(&self, source: Pixels) -> bool {
        self.pixels.format == source.format
            && source
                .width
                .checked_sub(self.left)
                .is_some_and(|w| w >= self.pixels.width)
            && source
                .height
                .checked_sub(self.top)
                .is_some_and(|h| h >= self.pixels.height)
    }

    pub fn rows(&self, plane: usize, input: usize, output: usize) -> Option<Rows> {
        let bytes = if self.depth == 8 { 1 } else { 2 };
        let left = self.left as usize * bytes;
        let width = self.pixels.width as usize * bytes;
        let top = (self.top >> plane) as usize;
        let count = (self.pixels.height >> plane) as usize;
        if left + width > input
            || width > output
            || (top + count).checked_mul(input)? > isize::MAX as usize
            || count.checked_mul(output)? > isize::MAX as usize
        {
            return None;
        }
        Some(Rows {
            offset: top * input + left,
            width,
            count,
        })
    }
}

pub(crate) struct Rows {
    pub offset: usize,
    pub width: usize,
    pub count: usize,
}
