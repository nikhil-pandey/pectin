//! QuartzCore texture selection from graphics/metal/texture_choice.h at d5eb7eab.
//! Native code owns each object and keeps the winning binding alive for the draw.

use crate::desktop::noise_table;
use core::ffi::{c_char, c_void};

const PRIMARY: u32 = 0;
const FRAGMENT: u32 = 1;
const REFERENCED: u32 = 2;
const VERTEX: u32 = 3;

pub(crate) fn candidate(
    kind: u32,
    width: usize,
    height: usize,
    format: usize,
    surface: bool,
) -> bool {
    width >= 2
        && height >= 2
        && (!matches!(kind, PRIMARY | FRAGMENT) || !noise_table(width, height, format, surface))
}

#[repr(C)]
pub(crate) struct Choice {
    pub chosen: *mut c_void,
    pub empty: *mut c_void,
    pub samples: usize,
    pub score: u64,
    pub label: *const c_char,
}

impl Choice {
    /// Return true when the native collector can stop walking this binding group.
    pub fn consider(
        &mut self,
        kind: u32,
        token: *mut c_void,
        samples: usize,
        area: u64,
        surface: bool,
    ) -> bool {
        if samples == 0 {
            if self.empty.is_null() {
                self.empty = token;
            }
            return false;
        }
        let score = area.wrapping_add(u64::from(surface) << 40);
        let label = match kind {
            PRIMARY => c"ftex3",
            FRAGMENT if score > self.score => c"ftex",
            REFERENCED => c"used",
            VERTEX => c"vtex",
            _ => return false,
        };
        self.chosen = token;
        self.label = label.as_ptr();
        self.samples = samples;
        self.score = score;
        kind != FRAGMENT
    }
}

pub(crate) fn samples(width: usize, height: usize, read: impl Fn(usize, usize) -> u32) -> usize {
    let step_x = (width / 24).max(1);
    let step_y = (height / 24).max(1);
    let mut count = 0;
    for y in (0..height).step_by(step_y) {
        let sample = |x| usize::from(read(x, y) & 0x00ff_ffff != 0);
        for x in (0..width).step_by(step_x) {
            count += sample(x);
        }
        // The icon probe counts independently even when it lands on the grid.
        if width >= 1024 {
            count += sample(width - 64);
        }
    }
    count
}
