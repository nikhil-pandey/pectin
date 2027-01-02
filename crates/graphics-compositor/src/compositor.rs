//! Surface formats and CPU uploads for WindowServer. Format values come from mfws.h.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod tests;

use crate::rings::BIG_CACHE_MAX;

pub const BGRA8: i32 = 0;
pub const RGBA8: i32 = 1;
pub const R8: i32 = 2;
pub const RG8: i32 = 3;
pub const XR10: i32 = 4;
pub const RGBA16F: i32 = 5;
pub const RGBA16F_RAW: i32 = 6;
pub const RGBA32F: i32 = 7;
pub const XR10_2P: i32 = 8;
pub const XR10_1P: i32 = 9;
pub const RGBA16U: i32 = 10;
pub const BGR10A2: i32 = 11;
pub const YCC422: i32 = 12;
pub const YCC422_YF: i32 = 13;
pub const YCC_2P: i32 = 14;
pub const X420: i32 = 15;
pub const RG16U: i32 = 16;

pub fn bytes_per_pixel(fmt: i32) -> u32 {
    match fmt {
        R8 | YCC_2P => 1,
        RG8 | YCC422 | YCC422_YF | X420 => 2,
        RGBA16F | RGBA16F_RAW | RGBA16U => 8,
        RGBA32F => 16,
        _ => 4,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub(crate) chroma_width: u32,
    pub(crate) chroma_height: u32,
    pub fmt: i32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Image>() == 20 && align_of::<Image>() == 4);
    assert!(offset_of!(Image, width) == 0);
    assert!(offset_of!(Image, height) == 4);
    assert!(offset_of!(Image, chroma_width) == 8);
    assert!(offset_of!(Image, chroma_height) == 12);
    assert!(offset_of!(Image, fmt) == 16);
};

#[derive(Default)]
pub struct Layout {
    pub pitch: u32,
    pub offset: u32,
    pub second_pitch: u32,
    pub size: u64,
}

impl Image {
    pub fn two_planes(self) -> bool {
        matches!(self.fmt, XR10_2P | YCC_2P | X420)
    }

    pub fn second_rows(self) -> u32 {
        match self.fmt {
            YCC_2P | X420 => self.chroma_height,
            _ => self.height,
        }
    }

    pub fn second_bytes(self) -> u32 {
        match self.fmt {
            YCC_2P => self.chroma_width.wrapping_mul(2),
            X420 => self.chroma_width.wrapping_mul(4),
            _ => self.width,
        }
    }

    // Compare active bytes only. A mismatch in the first plane ends the
    // lookup before accessing any alpha or chroma rows.
    pub fn matches(
        self,
        first: impl FnOnce(u32, u32) -> bool,
        second: impl FnOnce(u32, u32) -> bool,
    ) -> bool {
        first(
            self.width.wrapping_mul(bytes_per_pixel(self.fmt)),
            self.height,
        ) && (!self.two_planes()
            || self.second_rows() == 0
            || second(self.second_bytes(), self.second_rows()))
    }

    // Failure before the second plane leaves the caller's output fields untouched.
    pub fn layout(self) -> Option<Layout> {
        let bpp = bytes_per_pixel(self.fmt);
        if self.width > BIG_CACHE_MAX / bpp {
            return None;
        }
        let pitch = (self.width * bpp + 3) & !3;
        let mut size = u64::from(pitch) * u64::from(self.height);
        if size > u64::from(BIG_CACHE_MAX) {
            return None;
        }
        let mut layout = Layout {
            pitch,
            ..Layout::default()
        };
        if self.two_planes() {
            layout.offset = (size as u32 + 15) & !15;
            layout.second_pitch = self.second_bytes().wrapping_add(3) & !3;
            size = u64::from(layout.offset)
                + u64::from(layout.second_pitch) * u64::from(self.second_rows());
        }
        if size <= u64::from(BIG_CACHE_MAX) {
            layout.size = (size + 15) & !15;
        }
        Some(layout)
    }
}

// Equal pitches preserve padding on copy. Comparisons always ignore padding.
pub fn rows(
    stride: u32,
    pitch: u32,
    bytes: u32,
    height: u32,
) -> impl Iterator<Item = (usize, usize, usize)> {
    let compact = stride == bytes && pitch == bytes;
    let count = if compact { 1 } else { height };
    let len = if compact {
        bytes as usize * height as usize
    } else {
        bytes as usize
    };
    (0..count as usize).map(move |y| (y * stride as usize, y * pitch as usize, len))
}
