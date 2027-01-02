//! DesignWare APB SSI exchanges for the RP1 expansion header.
#![no_std]
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(
    test,
    deny(
        unsafe_code,
        unsafe_op_in_unsafe_fn,
        clippy::undocumented_unsafe_blocks
    )
)]

#[cfg(test)]
extern crate std;

pub mod ssi;

#[cfg(test)]
mod tests;

use core::mem::offset_of;
use ssi::{Rates, StatusCode, Transfer};

const _: () = {
    assert!(size_of::<Rates>() == 12 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, source) == 0 && offset_of!(Rates, requested) == 4);
    assert!(offset_of!(Rates, maximum) == 8);
    assert!(size_of::<StatusCode>() == 4 && StatusCode::Failed as u32 == 2);
    assert!(size_of::<Transfer>() == 12 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, status) == 0 && offset_of!(Transfer, hz) == 4);
    assert!(offset_of!(Transfer, count) == 8);
};
