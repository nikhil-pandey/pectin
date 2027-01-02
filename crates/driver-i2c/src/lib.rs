//! DesignWare I²C transactions for the RP1 expansion header.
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

pub mod transaction;

#[cfg(test)]
mod tests;

use core::mem::offset_of;
use transaction::{Result, Transfer};

const _: () = {
    assert!(size_of::<Result>() == 4 && Result::Failed as i32 == 2);
    assert!(size_of::<Transfer>() == 12 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, status) == 0 && offset_of!(Transfer, hz) == 4);
    assert!(offset_of!(Transfer, count) == 8);
};
