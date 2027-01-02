//! Presentation copies and full-surface clears.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use super::Surface;
use crate::compositor::{BGR10A2, BGRA8, RG16U, RGBA8, RGBA16F};
pub(crate) use crate::damage::MAX_RECTS;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Color(pub [f32; 4]);

#[repr(C)]
pub struct Clear {
    pub(crate) color: Color,
    pub(crate) action: u32,
}

#[repr(C)]
pub struct Quad([[f32; 10]; 6]);

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Color>() == 16 && align_of::<Color>() == 4 && offset_of!(Color, 0) == 0);
    assert!(size_of::<Clear>() == 20 && align_of::<Clear>() == 4);
    assert!(offset_of!(Clear, color) == 0 && offset_of!(Clear, action) == 16);
    assert!(size_of::<Quad>() == 240 && align_of::<Quad>() == 4 && offset_of!(Quad, 0) == 0);
};

pub(crate) const REJECT: u32 = 0;
const DRAW: u32 = 1;
pub(crate) const HARDWARE: u32 = 2;

impl Surface {
    pub fn clear(&self, input: Color) -> Clear {
        let color = Color(input.0.map(|x| x.clamp(0.0, 1.0)));
        let zero = color.0 == [0.0; 4];
        let supported = match self.fmt {
            BGRA8 | RGBA8 | RG16U | BGR10A2 => true,
            RGBA16F => zero,
            _ => false,
        };
        let bytes = if self.fmt == RGBA16F { 8 } else { 4 };
        let action = if self.width == 0 || self.height == 0 || (self.fmt == RG16U && !zero) {
            REJECT
        } else if supported
            && self.handle != 0
            && self.va != 0
            && self.bpp != 1
            && self.width <= 8192
            && self.height <= 8192
            && self.pitch >= self.width * bytes
            && self.offset & 3 == 0
            && self.fits(0, self.pitch, self.height)
        {
            HARDWARE
        } else {
            DRAW
        };
        Clear { color, action }
    }

    fn display_matches(&self, display: &Self) -> bool {
        display.fmt == BGRA8
            && display.handle != 0
            && self.handle != display.handle
            && self.width == display.width
            && self.height == display.height
    }

    pub fn can_pair(&self, display: &Self) -> bool {
        matches!(self.fmt, RGBA16F | BGRA8)
            && self.display_matches(display)
            && display.bpp == 4
            && display.fits(0, display.pitch, display.height)
    }

    pub fn can_copy_tiles(&self, display: &Self, count: i32) -> bool {
        (1..=MAX_RECTS as i32).contains(&count)
            && self.fmt == BGRA8
            && self.handle != 0
            && self.display_matches(display)
    }
}

// The clear uses pixel coordinates. A second render target reads the entire
// tile buffer in clip coordinates with zeroed texture and color attributes.
pub fn quad(width: u32, height: u32, color: Color, copy: bool) -> Quad {
    let (left, top, right, bottom) = if copy {
        (-1.0, 1.0, 1.0, -1.0)
    } else {
        (0.0, 0.0, width as f32, height as f32)
    };
    let [r, g, b, a] = if copy { [0.0; 4] } else { color.0 };
    let vertex = |x, y| [x, y, 0.0, 0.0, 0.0, 0.0, r, g, b, a];
    Quad([
        vertex(left, top),
        vertex(right, top),
        vertex(left, bottom),
        vertex(right, top),
        vertex(right, bottom),
        vertex(left, bottom),
    ])
}
