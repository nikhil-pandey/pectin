//! HEVC bitstream parsing, decoded picture buffer, commands and pacing.

#![no_std]
#![forbid(unsafe_code)]

mod decoder;
mod emit;
mod pace;
mod params;
mod slice;
mod types;

pub use {
    decoder::starts_picture,
    emit::Fifo,
    pace::Pace,
    types::{Config, DecodeResult, Decoder, MAX_SLOTS, Output, Picture, Slice, Sps, Status},
};
