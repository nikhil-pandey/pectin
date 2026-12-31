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

// Match pectin_half_byte in pixels.h, including signed and non-finite encodings.
fn half_byte(h: u16) -> u32 {
    if h & 0x8000 != 0 {
        return 0;
    }
    if h >= 0x3c00 {
        return 255;
    }
    let shift = 25 - (h >> 10);
    let significand = 1024 + u32::from(h & 1023);
    (significand * 255 + (1 << (shift - 1))) >> shift
}

fn xr_byte(bits: u32) -> u32 {
    ((bits & 1023).saturating_sub(384) >> 1).min(255)
}

/// The desktop only tests the low 24 bits of pectin_read_alpha. Channel
/// permutations preserve this test. XR10 with separate coverage is the only
/// format where a mask can turn a non-black sample into a black one.
fn lit(format: usize, bytes: usize, pixel: u64, mask: Option<u8>) -> bool {
    let word = pixel as u32;
    match bytes {
        1 | 2 => pixel as u8 != 0,
        8 => [0, 16, 32].into_iter().any(|shift| {
            let lane = (pixel >> shift) as u16;
            match format {
                552 | 553 => xr_byte(u32::from(lane >> 6)) != 0,
                115 => half_byte(lane) != 0,
                _ => lane >> 8 != 0,
            }
        }),
        _ => match format {
            90 | 94 => word & ((255 << 2) | (255 << 12) | (255 << 22)) != 0,
            550 | 551 | 554 | 555 => {
                let rgb = xr_byte(word) | xr_byte(word >> 10) | xr_byte(word >> 20);
                if format < 552 {
                    match mask {
                        Some(alpha) => alpha != 0 && rgb != 0,
                        None => rgb >= 4,
                    }
                } else {
                    rgb != 0
                }
            }
            _ => word & 0x00ff_ffff != 0,
        },
    }
}

pub(crate) fn samples(
    width: usize,
    height: usize,
    format: usize,
    bytes: usize,
    read: impl Fn(usize, usize) -> (u64, Option<u8>),
) -> usize {
    let step_x = (width / 24).max(1);
    let step_y = (height / 24).max(1);
    let mut count = 0;
    for y in (0..height).step_by(step_y) {
        let sample = |x| {
            let (pixel, mask) = read(x, y);
            usize::from(lit(format, bytes, pixel, mask))
        };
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
