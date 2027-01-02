// SPDX-License-Identifier: MIT
//! Display clock and EDID replies from display_properties.hpp and property_pair.hpp.
//! Framebuffer negotiation and display selection follow properties.hpp.

use crate::property;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::Sender;

pub fn clock(id: u32) -> bool {
    matches!(id, 13 | 14 | 16)
}

#[repr(C)]
pub(crate) struct Settings {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub pitch: u32,
    pub virtual_width: u32,
    pub virtual_height: u32,
}

pub(crate) fn settings(sender: &Sender<'_>, index: u32) -> Option<Settings> {
    // GET_DISPLAY_SETTINGS uses a 64-byte payload with a zero request length.
    // The index selects the display for this read without changing SET_DISPLAY_NUM.
    const TAG: u32 = 0x40014;
    const CAPACITY: u32 = 64;
    let mut words = [0; 6 + CAPACITY as usize / 4];
    words[5] = index;
    if !property::single(&mut words, TAG, 0, false, |w| sender.send(w))
        || !property::frame(&words, TAG, CAPACITY, 7 * 4)
        || words[4] & 0x7fff_ffff > CAPACITY
        || words[5] != index
    {
        return None;
    }
    Some(Settings {
        width: words[6],
        height: words[7],
        depth: words[8],
        pitch: words[9],
        virtual_width: words[10],
        virtual_height: words[11],
    })
}

// The encoder emits exactly one tag with no padding. Requiring its original
// position and capacity fixes the end word. A larger reported length is legal
// and never determines which bytes to read.
pub fn checked(words: &[u32], tag: u32, capacity: u32, [id, requested]: [u32; 2]) -> bool {
    const EDID: u32 = 0x30020;
    let required = if tag == EDID { 136 } else { 8 };
    if !property::frame(words, tag, capacity, required) {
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

// Keep this store out of line. LLVM combines an inlined loop into a call
// to the freestanding memcpy, which uses XNU's reserved x18 register.
#[inline(never)]
fn publish_word(chunk: &mut [MaybeUninit<u8>; 4], word: u32) {
    *chunk = word.to_le_bytes().map(MaybeUninit::new);
}

// Keep the caller's 128 bytes untouched until the entire reply is valid.
// A missing destination must not send a request.
pub(crate) fn edid(
    block: u32,
    output: Option<&mut [MaybeUninit<u8>; 128]>,
    send: impl FnMut(&mut [u32]) -> bool,
) -> bool {
    let Some(output) = output else { return false };
    let mut words = [0; 40];
    words[5] = block;
    if !property::single(&mut words, 0x30020, 4, true, send) {
        return false;
    }
    // The destination has byte alignment. Publish one little-endian word at a time.
    for (chunk, word) in output.as_chunks_mut::<4>().0.iter_mut().zip(&words[7..39]) {
        publish_word(chunk, *word);
    }
    true
}

pub fn blank_selected(index: u32, blank: bool, mut send: impl FnMut(&mut [u32]) -> bool) -> bool {
    let mut set = |id, value| {
        let mut words = [0, 0, 0, 0, 0, value, 0];
        property::single(&mut words, id, 4, false, &mut send) && words[4] == 0x8000_0004
    };
    let done = set(0x48013, index) && set(0x40002, u32::from(blank));
    // Display selection is global. Restore zero even if either command failed.
    let restored = set(0x48013, 0);
    done && restored
}

#[repr(C)]
pub struct Framebuffer {
    pub address: u64,
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub virtual_height: u32,
    pub pitch: u32,
    pub depth: u32,
}

#[repr(C)]
pub struct Diagnostic {
    pub width: u32,
    pub height: u32,
    pub double_buffer: u32,
    pub success: u32,
    pub response: u32,
    pub physical_status: u32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub allocation_status: u32,
    pub base: u32,
    pub size: u32,
    pub pitch: u32,
}

pub fn framebuffer(
    width: u32,
    height: u32,
    depth: u32,
    double_buffer: bool,
    mut send: impl FnMut(&mut [u32]) -> bool,
    mut report: impl FnMut(Diagnostic),
) -> Option<Framebuffer> {
    for buffers in (1..=1 + u32::from(double_buffer)).rev() {
        // Keep the four-byte pitch request and the extra word after the end tag.
        #[rustfmt::skip]
        let mut words = [
            144, 0,
            0x48003, 8, 8, width, height,
            0x48004, 8, 8, width, height.wrapping_mul(buffers),
            0x48009, 8, 8, 0, 0,
            0x48005, 4, 4, depth,
            0x48006, 4, 4, 0,
            0x40001, 8, 4, 4096, 0,
            0x40008, 4, 4, 0,
            0, 0,
        ];
        let success = send(&mut words);
        let base = words[28];
        let size = words[29];
        let pitch = words[33];
        report(Diagnostic {
            width,
            height,
            double_buffer: buffers - 1,
            success: u32::from(success),
            response: words[1],
            physical_status: words[4],
            physical_width: words[5],
            physical_height: words[6],
            allocation_status: words[27],
            base,
            size,
            pitch,
        });
        let address = u64::from(base & 0x3fff_ffff);
        if !success || address == 0 || size == 0 || pitch == 0 {
            continue;
        }
        let width = if words[5] == 0 { width } else { words[5] };
        let height = if words[6] == 0 { height } else { words[6] };
        if words[20] != depth
            || pitch & 3 != 0
            || u64::from(pitch) * 8 < u64::from(width) * u64::from(depth)
            || u64::from(pitch) * u64::from(height) > u64::from(size)
        {
            continue;
        }
        return Some(Framebuffer {
            address,
            size,
            width,
            height,
            virtual_height: if words[11] == 0 { height } else { words[11] },
            pitch,
            depth,
        });
    }
    None
}
