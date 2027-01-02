// SPDX-License-Identifier: MIT
//! BCM2712 display lists and cursor banks from display_bcm2712.cpp,
//! cursor.hpp and hvs_plane.hpp at 58257865.
#![forbid(unsafe_code)]

use super::{
    CONTEXT, CURSOR_SIDE, CursorPixels, CursorShape, DESKTOP_LINES, Output, PORT_LINES, Plane,
    Raster, Rect, available, coefficient_word,
};
use crate::link::{LIST_BASE, LIST_CAPACITY, PLANE_WORDS, channel};

const BANK_BYTES: u64 = size_of::<CursorPixels>() as u64;
const BANKS: usize = 3;
const LIST_WORDS: u32 = 0x30;
const FILTER_WORDS: u32 = 11;
const END: u32 = 1 << 31;

// Three independently armed lists and one immutable filter per output.
pub const fn first(secondary: bool) -> u32 {
    if secondary { 0x6a0 } else { 0x600 }
}

const fn filter(secondary: bool) -> u32 {
    first(secondary) + BANKS as u32 * LIST_WORDS
}

pub const fn end(secondary: bool) -> u32 {
    filter(secondary) + FILTER_WORDS
}

const _: () = {
    assert!(CONTEXT == 0xc0c0_c0c0);
    // Fixed-alpha RGB uses at most 4096 * 3 * 4 / 128 line units for polyphase,
    // or 4096 * 4 * 2 / 128 for trapezoid. Reserve the tail for RGBA.
    assert!(DESKTOP_LINES + CURSOR_SIDE as u32 * 4 * 4 / 128 <= PORT_LINES);
    assert!(BANK_BYTES == 65536 && BANKS as u64 * BANK_BYTES == 192 * 1024);
    assert!(PLANE_WORDS as u32 <= LIST_WORDS);
    assert!(2 * (Plane::LIMIT as u32) < LIST_WORDS);
    assert!(end(false) <= first(true) && end(true) <= LIST_CAPACITY);
};

pub fn load_filter(secondary: bool, mut write: impl FnMut(u32, u32)) {
    for i in 0..FILTER_WORDS {
        write(LIST_BASE + 4 * (filter(secondary) + i), coefficient_word(i));
    }
}

// A desktop-only flip may reuse a bitmap from an earlier display list.
// Remember which image the active and pending lists still reference.
#[repr(C)]
pub struct Storage {
    pub images: [u32; BANKS],
    pub current: u32,
}

#[repr(C)]
pub struct Frame {
    pub layout: Raster,
    pub area: Rect,
    pub width: u32,
    pub height: u32,
    pub port: u32,
    pub channel: u32,
    pub later: bool,
    pub secondary: bool,
    pub blanked: bool,
}

impl Plane {
    fn emit(&self, offset: &mut u32, write: &mut impl FnMut(u32, u32)) {
        for &word in self.words.iter().take(self.size as usize) {
            write(*offset, word);
            *offset += 4;
        }
    }
}

pub struct Publication<'a> {
    pub frame: &'a Frame,
    pub primary: &'a [u32; 8],
    pub shape: &'a CursorShape,
    pub address: u64,
    pub upload: bool,
}

impl Publication<'_> {
    pub fn commit(
        &self,
        storage: &mut Storage,
        read: impl Fn(u32) -> u32,
        mut write: impl FnMut(u32, u32),
        upload: impl FnOnce(u32),
        barrier: impl FnOnce(),
    ) -> u32 {
        let frame = self.frame;
        let registers = channel(frame.later, frame.channel);
        let active = read(registers.active) & 0xfff;
        let pending = read(registers.head) & 0xfff;
        let start = first(frame.secondary);
        // Never modify the active list or the next one armed for vblank.
        let free = |slot| slot != active && slot != pending;
        let index = if free(start) {
            0
        } else if free(start + LIST_WORDS) {
            1
        } else {
            2
        };
        let slot = start + index as u32 * LIST_WORDS;
        let mut offset = LIST_BASE + 4 * slot;
        if !frame.blanked {
            let output = Output {
                width: frame.width,
                height: frame.height,
                port: frame.port,
                filter: filter(frame.secondary),
            };
            let mut desktop = Plane::default();
            desktop.desktop(self.primary, frame.layout, output, frame.area);
            desktop.emit(&mut offset, &mut write);

            if self.upload {
                let image = |slot: u32| slot.wrapping_sub(start) / LIST_WORDS;
                storage.current = available(&storage.images, image(active), image(pending));
                upload(storage.current);
            }
            storage.images[index] = storage.current;
            let address = self
                .address
                .wrapping_add(u64::from(storage.current) * BANK_BYTES);
            let source = Rect {
                width: self.shape.width,
                height: self.shape.height,
                ..Rect::default()
            };
            let mut pointer = Plane::default();
            pointer.cursor(self.shape.rect, source, output, address, self.primary[0]);
            pointer.emit(&mut offset, &mut write);
        }
        write(offset, END);
        barrier();
        // LPTRS arms the new list. DL reports the latched address and is read-only.
        write(registers.head, slot & 0xfff);
        slot
    }
}
