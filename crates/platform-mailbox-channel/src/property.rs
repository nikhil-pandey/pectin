// SPDX-License-Identifier: MIT
//! Fixed property encoding and reply checks from properties.hpp and property_frame.hpp.
//! Preserve partial replies in the original frame even when transport fails.
#![forbid(unsafe_code)]

const RESPONSE: u32 = 0x8000_0000;

// The caller reports the tag status even when transport fails. An answered
// all-zero address is copied to the caller before it is rejected.
pub fn board_mac(send: impl FnMut(&mut [u32]) -> bool) -> (u32, Option<[u8; 6]>) {
    let mut words = [0; 8];
    let success = single(&mut words, 0x10003, 0, false, send);
    let status = words[4];
    if !success || status & RESPONSE == 0 {
        return (status, None);
    }
    let [a, b, c, d] = words[5].to_le_bytes();
    let [e, f, ..] = words[6].to_le_bytes();
    (status, Some([a, b, c, d, e, f]))
}

// GET_DISPLAY_ID takes a compacted firmware index and returns exactly
// one word. Share this request with the two-output boot capture.
pub fn display_id(index: u32, send: impl FnMut(&mut [u32]) -> bool) -> Option<u32> {
    let mut words = [0, 0, 0, 0, 0, index, 0];
    single(&mut words, 0x40016, 4, true, send).then_some(words[5])
}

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
    request_bytes & RESPONSE == 0 && checked_display_reply(words, tag, capacity, request)
}

/// A one-word ID request with room for the ID and one result. Ordinary
/// telemetry accepts a successful exchange even if no tag status was set.
pub fn query(
    tag: u32,
    id: u32,
    checked: bool,
    send: impl FnMut(&mut [u32]) -> bool,
) -> Option<u32> {
    let mut words = [0, 0, 0, 0, 0, id, 0, 0];
    single(&mut words, tag, 4, checked, send).then_some(words[6])
}

// The encoder emits exactly one tag with no padding. Requiring its original
// position and capacity fixes the end word. A larger reported length is legal
// and never determines which bytes to read.
fn checked_display_reply(
    words: &[u32],
    tag: u32,
    capacity: u32,
    [id, requested]: [u32; 2],
) -> bool {
    const EDID: u32 = 0x30020;
    let required = if tag == EDID { 136 } else { 8 };
    if !frame(words, tag, capacity, required) {
        return false;
    }
    let [_, _, _, _, _, returned_id, value, ..] = words else {
        return false;
    };
    if *returned_id != id {
        return false;
    }
    if tag == EDID {
        return capacity == 136 && *value == 0;
    }
    if id == 0 || capacity == 136 {
        return false;
    }
    match tag {
        0x38001 => value & 2 == 0 && (value ^ requested) & 1 == 0, // Exact state, present.
        0x38002 => capacity >= 12 && *value != 0,                  // Firmware may adjust the rate.
        0x30002 | 0x30004 => *value != 0,
        _ => false,
    }
}

// Board and display callers issue only these fixed-size properties.
// Count and ID need a complete, answered tag. The ordinary setters and reads
// use the transport status alone, as in vc_mailbox.cpp at 7c4949aa.
pub fn request(tag: u32, x: u32, y: u32, send: impl FnMut(&mut [u32]) -> bool) -> Option<[u32; 2]> {
    let (request_bytes, checked) = match tag {
        0x10002 => (0, false), // board revision
        0x40013 => (0, true),  // display count
        0x40016 => {
            return display_id(x, send).map(|id| [id, 0]);
        }
        0x4800e | 0x40002 => (4, false), // vsync, blank
        0x40003 | 0x48009 => {
            let mut words = [0, 0, 0, 0, 0, x, y, 0];
            let read = tag == 0x40003;
            if !single(&mut words, tag, if read { 0 } else { 8 }, false, send)
                || (read && (words[5] == 0 || words[6] == 0))
            {
                return None;
            }
            return Some([words[5], words[6]]);
        }
        _ => return None,
    };
    let mut words = [0, 0, 0, 0, 0, x, 0];
    single(&mut words, tag, request_bytes, checked, send).then_some([words[5], 0])
}
