// SPDX-License-Identifier: MIT
//! Common VideoCore clock requests from platform-mailbox/src/{clock,display}.rs.
#![forbid(unsafe_code)]

use crate::{MEASURED, RATE, property};

pub fn display(id: u32) -> bool {
    matches!(id, 13 | 14 | 16)
}

pub const MAX_RATE: u32 = 0x30004;
pub const SET_STATE: u32 = 0x38001;
pub const SET_RATE: u32 = 0x38002;

/// Only display clock configuration requests select the stricter reply
/// checks. Measured rates follow the same rules for every clock.
pub fn request(
    tag: u32,
    id: u32,
    value: u32,
    skip_turbo: u32,
    send: impl FnMut(&mut [u32]) -> bool,
) -> Option<u32> {
    let checked = display(id);
    match tag {
        RATE | MAX_RATE => property::query(tag, id, checked, send),
        MEASURED => property::query(tag, id, false, send),
        SET_STATE => {
            let mut words = [0, 0, 0, 0, 0, id, value, 0];
            property::single(&mut words, tag, 8, checked, send).then_some(words[6])
        }
        SET_RATE => {
            let mut words = [0, 0, 0, 0, 0, id, value, skip_turbo, 0];
            property::single(&mut words, tag, 12, checked, send).then_some(words[6])
        }
        _ => None,
    }
}
