//! HEVC bitstream parsing, decoded picture buffer, commands and pacing.

#![no_std]
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

#[cfg(test)]
extern crate std;

mod cabac;
#[cfg(test)]
mod commands;
mod decoder;
#[cfg(test)]
mod decoder_test;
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
