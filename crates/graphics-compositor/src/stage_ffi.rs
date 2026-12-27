//! Value-only exports for graphics/compositor/stage.h.
#![allow(unsafe_code, reason = "unique C export names for stage.h")]

use crate::stage::{self, Stages};

// SAFETY: The unique C definition returns four consecutive signed 32-bit fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_stages(
    fs: i32,
    op: i32,
    first: i32,
    second: i32,
    texfn: i32,
    taps: i32,
    symmetry: i32,
) -> Stages {
    stage::normalise(fs, op, [first, second], texfn, taps, symmetry).unwrap_or(Stages::INVALID)
}

// SAFETY: Unique int-to-int export matching stage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_factor(value: i32) -> i32 {
    stage::factor(value)
}

// SAFETY: Unique int-to-int export matching stage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_mode(value: i32) -> i32 {
    stage::mode(value)
}
