// SPDX-License-Identifier: MIT
//! Fixed property encoding and reply checks from properties.hpp and property_frame.hpp.
//! Keep partial replies in the original frame even when transport fails.

use crate::display;
use pectin_platform_mailbox_channel::Sender;

const RESPONSE: u32 = 0x8000_0000;

pub fn frame(words: &[u32], tag: u32, capacity: u32, required: u32) -> bool {
    let [size, response, id, bytes, flags, data @ .., end] = words else {
        return false;
    };
    tag != 0
        && required <= capacity
        && data.len() == capacity.div_ceil(4) as usize
        && words.len() <= (u32::MAX / 4) as usize
        && *size == words.len() as u32 * 4
        && *response == RESPONSE
        && *id == tag
        && *bytes == capacity
        && flags & RESPONSE != 0
        && flags & !RESPONSE >= required
        && *end == 0
}

pub fn single(
    words: &mut [u32],
    tag: u32,
    request_bytes: u32,
    checked: bool,
    mut send: impl FnMut(&mut [u32]) -> bool,
) -> bool {
    let count = words.len();
    let [size, response, id, bytes, flags, data @ .., end] = words else {
        return false;
    };
    let capacity = data.len() as u32 * 4;
    *size = count as u32 * 4;
    *response = 0;
    *id = tag;
    *bytes = capacity;
    *flags = request_bytes;
    *end = 0;

    let request = data.first_chunk::<2>().copied();
    if !send(words) {
        return false;
    }
    if !checked {
        return true;
    }
    if capacity == 4 {
        // Display count and ID require exactly one returned word. The
        // clock and EDID validators intentionally accept longer replies.
        return frame(words, tag, 4, 4) && matches!(words, [_, _, _, _, 0x8000_0004, ..]);
    }
    let Some(request) = request else {
        return false;
    };
    request_bytes & RESPONSE == 0 && display::checked(words, tag, capacity, request)
}

/// A one-word ID request with room for the ID and one result. Ordinary
/// telemetry accepts a successful exchange even if no tag status was set.
pub(crate) fn query(sender: &Sender<'_>, tag: u32, id: u32, checked: bool) -> Option<u32> {
    let mut words = [0, 0, 0, 0, 0, id, 0, 0];
    single(&mut words, tag, 4, checked, |w| sender.send(w)).then_some(words[6])
}
