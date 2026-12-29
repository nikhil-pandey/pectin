//! SAND columns and decoder scratch space.

#![forbid(unsafe_code)]

use crate::abi::{MAX_SIDE, Sizes, Status};

#[cfg(test)]
mod tests;

const PAGE: u32 = 16384;
const STRIPE_BYTES: u32 = 128;
const MAX_LUMA: u32 = 8_912_896;

pub(crate) fn stripe_samples(depth: u32) -> u32 {
    if depth == 8 { 128 } else { 96 }
}

pub fn sizes(width: u32, height: u32, depth: u32) -> Result<Sizes, Status> {
    if !matches!(depth, 8 | 10) {
        return Err(Status::BitDepth);
    }
    if !(16..=MAX_SIDE).contains(&width)
        || !(16..=MAX_SIDE).contains(&height)
        || width * height > MAX_LUMA
    {
        return Err(Status::Size);
    }

    // Each stripe stores all its luma rows before its chroma rows.
    let stripe = stripe_samples(depth);
    let columns = width.div_ceil(stripe);
    let padded_width = columns * stripe;
    let rows = height.next_multiple_of(16);
    let lines = rows + rows / 2;
    let pitch = lines * STRIPE_BYTES;
    let motion_pitch = padded_width.next_multiple_of(64);
    let samples = padded_width * rows;
    let prediction = samples * 3 / 8;
    let coefficients = samples * 3 / 2;

    // Reserve 12 bits per sample through 2^20, then four or five bits per sample.
    const FIRST: u32 = 1 << 20;
    let bitstream = if samples <= FIRST {
        coefficients
    } else {
        FIRST * 3 / 2 + (samples - FIRST) / 8 * if depth == 8 { 4 } else { 5 }
    };

    Ok(Sizes {
        columns,
        column_height: lines,
        luma_pitch: pitch,
        chroma_offset: rows * STRIPE_BYTES,
        output: columns * pitch,
        motion_pitch,
        motion: motion_pitch * 4 * height.div_ceil(64),
        prediction: prediction.next_multiple_of(PAGE),
        coefficients: coefficients.next_multiple_of(PAGE),
        fifo: 8192 * 8,
        bitstream: bitstream.next_multiple_of(PAGE),
    })
}
