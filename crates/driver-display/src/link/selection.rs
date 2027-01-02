// SPDX-License-Identifier: MIT
//! DVP reset and HVS6 setup from drivers/display/{output_engine,level_cycle,
//! descriptor_setup,hvs_layout,board_planes,word_access}.hpp at 751833ff.
//! HDMI settings and register sequences retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::completion::Bus;
use super::pipeline::Region;
use super::{LIST_CAPACITY, PLANE_WORDS, Plane, channel};

const LIST_BASE: u32 = 0x4000;
const GLOBAL: u32 = 0x20;
const ENABLED: u32 = 1 << 31;
const RESET: u32 = 1 << 30;

pub(super) const fn priority_offset(later: bool) -> u32 {
    if later { 0x38 } else { 0xb8 }
}

const BUFFERS: [u32; 3] = {
    // Pack the upper and lower boundaries of each composite output buffer.
    let unit = 0xf00;
    let offset = 0x10;
    assert!(unit <= 0xffff / 9);
    let top = [9 * unit, 5 * unit, unit];
    let bottom = [top[1] + offset, top[2] + offset, 0];
    assert!(top[0] - top[1] == 0x3c00 && top[1] - top[2] == 0x3c00);
    assert!(offset <= top[0] - top[1] && offset <= top[1] - top[2]);
    assert!(top[0] - bottom[0] == 0x3bf0 && top[1] - bottom[1] == 0x3bf0);
    assert!(top[2] - bottom[2] == 0x0f00);
    [
        top[0] << 16 | bottom[0],
        top[1] << 16 | bottom[1],
        top[2] << 16 | bottom[2],
    ]
};

const _: () = {
    assert!(BUFFERS[0] == 0x8700_4b10 && BUFFERS[1] == 0x4b00_0f10 && BUFFERS[2] == 0x0f00_0000);
    assert!(PLANE_WORDS >= 8 && PLANE_WORDS as u32 <= LIST_CAPACITY);
    assert!(LIST_BASE.is_multiple_of(4) && LIST_BASE + 4 * LIST_CAPACITY <= 0x1a000);
    assert!(GLOBAL.is_multiple_of(4) && GLOBAL < LIST_BASE);
    assert!(priority_offset(false) == 0xb8 && priority_offset(true) == 0x38);
    let mut revision = 0;
    while revision < 2 {
        let later = revision == 1;
        let priority = priority_offset(later);
        assert!(priority.is_multiple_of(4) && priority + 8 <= LIST_BASE);
        let mut port = 0;
        while port < 3 {
            let c = channel(later, port);
            assert!(c.head.is_multiple_of(4) && c.head < LIST_BASE);
            assert!(c.buffer.is_multiple_of(4) && c.buffer < LIST_BASE);
            port += 1;
        }
        revision += 1;
    }
};

// The shared HVS is initialized once for both ports. A partial setup stays
// blocked for the lifetime of the device. No failed programming rolls back.
#[repr(transparent)]
#[derive(Default)]
pub struct Setup(u8);

impl Setup {
    fn apply(&mut self, hvs: &impl Region, later: bool) -> bool {
        if !hvs.valid() {
            return false;
        }
        let revision = if later { 0x54 } else { 0x53 };
        if self.0 != 0 {
            return self.0 == revision;
        }
        let Some(current) = hvs.read(GLOBAL) else {
            return false;
        };
        self.0 = 0xff;
        if current & ENABLED == 0 {
            hvs.write(GLOBAL, 0x8020_00f0);
        }
        let priority = priority_offset(later);
        hvs.write(priority, u32::MAX);
        hvs.write(priority + 4, u32::MAX);
        for (i, &word) in BUFFERS.iter().enumerate().rev() {
            hvs.write(channel(later, i as u32).buffer, word);
        }
        self.0 = revision;
        true
    }
}

fn reset(io: &impl Bus, port: u32) -> bool {
    let controller = io.controller();
    if !controller.replace_word(8, 1 << (3 + port), 0) {
        return false;
    }
    // The request and release use one snapshot, even if already asserted.
    let Some(initial) = controller.read(4) else {
        return false;
    };
    let mask = 1 << (1 + port);
    controller.write(4, initial | mask);
    io.delay_us(10);
    controller.write(4, initial & !mask);
    io.delay_us(10);
    io.video().write(0, 0);
    io.dvp().replace::<0xbc, 2>(2)
}

// The cursor owner consumes this prefix in initialized RAM. A whole copy
// lowers to a freestanding memcpy that clobbers XNU's reserved x18.
#[inline(never)]
fn record_prefix(prefix: &mut [u32; 8], plane: &Plane) {
    for (dst, &word) in prefix.iter_mut().zip(&plane.words) {
        if *dst != word {
            *dst = word;
        }
    }
}

pub fn select(
    io: &impl Bus,
    port: u32,
    later: bool,
    setup: &mut Setup,
    slot: u32,
    plane: &Plane,
    prefix: &mut [u32; 8],
) -> bool {
    if port >= 2 || !reset(io, port) {
        return false;
    }
    // All channel heads precede the list bank. Require the complete image
    // to fit linearly before initializing the scaler or writing any words.
    let hvs = io.hvs();
    if slot > LIST_CAPACITY - PLANE_WORDS as u32 || !setup.apply(&hvs, later) || !hvs.valid() {
        return false;
    }
    let registers = channel(later, port);
    let start = LIST_BASE + 4 * slot;
    for (i, &word) in plane.words.iter().enumerate() {
        hvs.write(start + 4 * i as u32, word);
    }
    io.dsb_sy();
    hvs.write(registers.head, slot);
    record_prefix(prefix, plane);
    hvs.write(registers.control0, RESET);
    if !hvs.replace_word(registers.control1, 0x101, 0x100) {
        return false;
    }
    hvs.write(registers.control0, plane.control);
    true
}
