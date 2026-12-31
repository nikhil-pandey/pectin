// SPDX-License-Identifier: MIT
//! Fixed property encoding and reply checks from properties.hpp and property_frame.hpp.
//! Keep partial replies in the original frame even when transport fails.

use crate::display;
use core::mem::MaybeUninit;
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

// The caller reports the tag status even when transport fails. An answered
// all-zero address is copied to the caller before it is rejected.
pub(crate) fn board_mac(sender: &Sender<'_>) -> (u32, Option<[u8; 6]>) {
    let mut words = [0; 8];
    let success = single(&mut words, 0x10003, 0, false, |w| sender.send(w));
    let status = words[4];
    if !success || status & RESPONSE == 0 {
        return (status, None);
    }
    let [a, b, c, d] = words[5].to_le_bytes();
    let [e, f, ..] = words[6].to_le_bytes();
    (status, Some([a, b, c, d, e, f]))
}

pub(crate) fn board_serial(sender: &Sender<'_>) -> u64 {
    let mut words = [0; 8];
    if !single(&mut words, 0x10004, 0, false, |w| sender.send(w))
        || words[4] & RESPONSE == 0
        || words[4] & !RESPONSE < 8
    {
        return 0;
    }
    u64::from(words[5]) | (u64::from(words[6]) << 32)
}

// Unlike decoder clock measurement, the general VideoCore command advertises
// only the text capacity and accepts an answered tag regardless of its length.
#[inline(never)]
pub(crate) fn command(
    sender: &Sender<'_>,
    input: &[u8],
    output: &mut [MaybeUninit<u8>],
) -> Option<u32> {
    const CAPACITY: usize = 1024;
    const WORDS: usize = 7 + CAPACITY / 4;
    const _: () = assert!(WORDS * 4 <= 4096);
    if input.len() >= CAPACITY - 1 || output.len() < 2 {
        return None;
    }
    let mut words = [0_u32; WORDS];
    words[0] = (WORDS * 4) as u32;
    words[2] = 0x30080;
    words[3] = CAPACITY as u32;
    for (word, group) in words[6..WORDS - 1].iter_mut().zip(input.chunks(4)) {
        *word = group
            .iter()
            .rev()
            .fold(0, |value, &byte| (value << 8) | u32::from(byte));
    }
    if !sender.send(&mut words) || words[4] & RESPONSE == 0 {
        return None;
    }
    let limit = output.len() - 1;
    let text = words[6..WORDS - 1]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .take(limit)
        .take_while(|&byte| byte != 0);
    for (slot, byte) in output.iter_mut().zip(text.chain(core::iter::once(0))) {
        slot.write(byte);
    }
    Some(words[5])
}
