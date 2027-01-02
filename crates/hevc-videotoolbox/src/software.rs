//! Apple's software decoder used by the engine for replay and unsupported pictures.
#![forbid(unsafe_code)]

// VTErrors.h and CMTime.h. Replay numbers provide unique presentation times even
// when pictures arrive without timestamps from the outer decompression session.
pub(crate) const ASYNCHRONOUS: u32 = 1;
pub(crate) const DO_NOT_OUTPUT: u32 = 2;
pub(crate) const MALFUNCTION: i32 = -12911;
pub(crate) const VALID: u32 = 1;
pub(crate) const SHOULD_PROPAGATE: u32 = 1;
pub(crate) const BLOCK_SOURCE_VERSION: u32 = 0;

#[derive(Default)]
#[repr(C, packed(4))]
pub(crate) struct Time {
    pub(crate) value: i64,
    pub(crate) scale: i32,
    pub(crate) flags: u32,
    pub(crate) epoch: i64,
}

#[repr(C)]
pub(crate) struct Timing {
    pub(crate) duration: Time,
    pub(crate) presentation: Time,
    pub(crate) decode: Time,
}

impl Timing {
    pub(crate) fn new(number: u64) -> Self {
        Self {
            duration: Time::default(),
            presentation: Time {
                value: number as i64,
                scale: 1000,
                flags: VALID,
                epoch: 0,
            },
            decode: Time::default(),
        }
    }
}

pub(crate) fn decode_flags(hidden: bool) -> u32 {
    ASYNCHRONOUS | if hidden { DO_NOT_OUTPUT } else { 0 }
}

#[repr(C)]
pub(crate) struct Deadline {
    pub(crate) seconds: i64,
    pub(crate) nanos: i64,
}

impl Deadline {
    // Give the decoder 50 ms to finish before flushing it for more input.
    pub(crate) fn new(seconds: i64, micros: impl Into<i64>) -> Self {
        let nanos = micros.into() * 1000 + 50_000_000;
        Self {
            seconds: seconds.wrapping_add(nanos / 1_000_000_000),
            nanos: nanos % 1_000_000_000,
        }
    }
}

// Match the CoreMedia assertions in test_support/layout.rs.
const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    // The Linux fixture checks the same values and LP64 layouts as the
    // macOS SDK assertions without redeclaring VideoToolbox in C.
    assert!(ASYNCHRONOUS == 1 && DO_NOT_OUTPUT == 2 && MALFUNCTION == -12911);
    assert!(VALID == 1 && SHOULD_PROPAGATE == 1 && BLOCK_SOURCE_VERSION == 0);
    assert!(size_of::<isize>() == 8 && size_of::<u32>() == 4 && size_of::<i32>() == 4);
    assert!(size_of::<Time>() == 24 && align_of::<Time>() == 4);
    assert!(offset_of!(Time, value) == 0 && offset_of!(Time, scale) == 8);
    assert!(offset_of!(Time, flags) == 12 && offset_of!(Time, epoch) == 16);
    assert!(size_of::<Timing>() == 72 && align_of::<Timing>() == 4);
    assert!(offset_of!(Timing, duration) == 0 && offset_of!(Timing, presentation) == 24);
    assert!(offset_of!(Timing, decode) == 48);
    assert!(size_of::<Deadline>() == 16 && offset_of!(Deadline, nanos) == 8);
};
