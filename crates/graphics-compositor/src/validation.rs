//! Preserve the first decline reason and the unsigned arithmetic of mfws.c.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub mod presentation;

use crate::compositor::*;
use crate::stage::*;
use core::ffi::CStr;

const NONE: i32 = 0;
const SOURCE_OVER: i32 = 1;
const SDF_UNION: i32 = 6;
type Validation = Result<(), &'static CStr>;

#[repr(C)]
#[derive(Default)]
pub struct Surface {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) len: u32,
    pub(crate) bpp: u32,
    pub(crate) fmt: i32,
    pub(crate) cpu: u32,
    pub(crate) alpha_cpu: u32,
    pub(crate) alpha_offset: u32,
    pub(crate) alpha_pitch: u32,
    pub(crate) chroma_width: u32,
    pub(crate) chroma_height: u32,
    pub(crate) mip: u32,
    pub(crate) normalized: u32,
    pub(crate) linear: u32,
    pub(crate) next_width: u32,
    pub(crate) next_height: u32,
    pub(crate) next_pitch: u32,
    pub(crate) next_offset: u32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Surface>() == 88 && align_of::<Surface>() == 4);
    assert!(offset_of!(Surface, handle) == 0);
    assert!(offset_of!(Surface, va) == 4);
    assert!(offset_of!(Surface, offset) == 8);
    assert!(offset_of!(Surface, width) == 12);
    assert!(offset_of!(Surface, height) == 16);
    assert!(offset_of!(Surface, pitch) == 20);
    assert!(offset_of!(Surface, len) == 24);
    assert!(offset_of!(Surface, bpp) == 28);
    assert!(offset_of!(Surface, fmt) == 32);
    assert!(offset_of!(Surface, cpu) == 36);
    assert!(offset_of!(Surface, alpha_cpu) == 40);
    assert!(offset_of!(Surface, alpha_offset) == 44);
    assert!(offset_of!(Surface, alpha_pitch) == 48);
    assert!(offset_of!(Surface, chroma_width) == 52);
    assert!(offset_of!(Surface, chroma_height) == 56);
    assert!(offset_of!(Surface, mip) == 60);
    assert!(offset_of!(Surface, normalized) == 64);
    assert!(offset_of!(Surface, linear) == 68);
    assert!(offset_of!(Surface, next_width) == 72);
    assert!(offset_of!(Surface, next_height) == 76);
    assert!(offset_of!(Surface, next_pitch) == 80);
    assert!(offset_of!(Surface, next_offset) == 84);
};

impl Surface {
    pub(crate) fn cpu_image(&self) -> Option<Image> {
        (self.handle == 0).then_some(Image {
            width: self.width,
            height: self.height,
            chroma_width: self.chroma_width,
            chroma_height: self.chroma_height,
            fmt: self.fmt,
        })
    }

    fn fits(&self, extra: u32, pitch: u32, rows: u32) -> bool {
        u64::from(self.offset) + u64::from(extra) + u64::from(pitch) * u64::from(rows)
            <= u64::from(self.len)
    }

    fn chroma_valid(&self) -> bool {
        let bo = self.handle != 0;
        if self.fmt == X420
            && (self.pitch & 3 != 0
                || self.alpha_pitch & 3 != 0
                || (bo && self.alpha_offset & 3 != 0)
                || self.chroma_width > self.alpha_pitch / 4)
        {
            return false;
        }
        if self.chroma_width == 0
            || self.chroma_height == 0
            || self.chroma_width > self.width
            || self.chroma_height > self.height
            || self.alpha_pitch < self.chroma_width.wrapping_mul(2)
            || self.alpha_pitch & 1 != 0
        {
            return false;
        }
        if bo {
            self.alpha_offset & 1 == 0
                && self.fits(self.alpha_offset, self.alpha_pitch, self.chroma_height)
        } else {
            self.alpha_cpu != 0
        }
    }

    pub fn target(
        &self,
        op: i32,
        blend: i32,
        edge: i32,
        taps: i32,
        textures: [i32; 2],
    ) -> Validation {
        if textures.contains(&RG16U) {
            return Err(c"uint-tex");
        }
        let f16 = self.fmt == RGBA16F;
        match op {
            COPY_CLAMP if !matches!(blend, NONE | SOURCE_OVER) || !(0..=4).contains(&edge) => {
                return Err(c"copy-clamp-args");
            }
            CS_CAP_DS if blend != NONE || !(0..=2).contains(&edge) => {
                return Err(c"cs-cap-ds-args");
            }
            HDR_BACKDROP_QUARTER
                if !f16
                    || textures[0] != RGBA16F_RAW
                    || blend != NONE
                    || !matches!(edge, 0 | 1) =>
            {
                return Err(c"hdr-backdrop-args");
            }
            CS_BLUR
                if !matches!(blend, NONE | SOURCE_OVER) || !matches!(taps, 0..=8 | 102..=164) =>
            {
                return Err(c"cs-blur-args");
            }
            SDF_OUT if !f16 || !matches!(blend, NONE | SDF_UNION) => return Err(c"sdf-out-target"),
            _ => {}
        }
        if blend == SDF_UNION && op != SDF_OUT {
            return Err(c"sdfu-op");
        }
        if self.fmt == BGR10A2 && (op != COPY_CLAMP || blend != NONE) {
            return Err(c"hdr10-op");
        }
        let bytes = if f16 { 8 } else { 4 };
        if self.handle == 0
            || self.va == 0
            || !matches!(
                self.fmt,
                BGRA8 | RGBA8 | XR10 | XR10_2P | XR10_1P | RGBA16F | BGR10A2
            )
            || self.bpp == 1
            || self.width > 8192
            || self.height > 8192
            || self.pitch < self.width * bytes
            || self.offset & 3 != 0
            || !self.fits(0, self.pitch, self.height)
            || (self.fmt == XR10_2P
                && (self.alpha_pitch < self.width
                    || !self.fits(self.alpha_offset, self.alpha_pitch, self.height)))
        {
            return Err(c"dst-bounds");
        }
        Ok(())
    }

    pub fn texture(&self, op: i32, index: i32, target: u32) -> Validation {
        if op == VBLUR && index == 0 {
            if self.fmt != RGBA32F || self.width < 2 || self.height < 2 {
                return Err(c"vblur-sat");
            }
        } else {
            if !(BGRA8..=X420).contains(&self.fmt) || self.fmt == RGBA32F {
                return Err(c"tex-fmt");
            }
            // Only the QuartzCore stage sampler converts Y'CbCr to RGB.
            if matches!(self.fmt, YCC422 | YCC422_YF | YCC_2P | X420)
                && !matches!(
                    op,
                    IMG | MUA | M1A | SHADOW | PNC | BDS | BVC | VCM | LRP | ADD | SPL | S1A
                )
            {
                return Err(c"ycc-op");
            }
        }
        let bpp = bytes_per_pixel(self.fmt);
        if self.width == 0 || self.height == 0 || self.pitch < self.width.wrapping_mul(bpp) {
            return Err(c"tex-dims");
        }
        let chroma = matches!(self.fmt, YCC_2P | X420);
        if self.handle == 0 {
            if self.cpu == 0 || !self.fits(0, self.pitch, self.height) || self.mip != 0 {
                return Err(c"tex-cpu-bounds");
            }
            if self.fmt == XR10_2P && (self.alpha_cpu == 0 || self.alpha_pitch < self.width) {
                return Err(c"xr10-2p-cpu");
            }
            if chroma && !self.chroma_valid() {
                return Err(c"ycc-2p-cpu");
            }
            return Ok(());
        }
        if self.va == 0 || self.offset & 3 != 0 || !self.fits(0, self.pitch, self.height) {
            return Err(c"tex-bo-bounds");
        }
        if self.fmt == XR10_2P
            && (self.alpha_pitch < self.width
                || !self.fits(self.alpha_offset, self.alpha_pitch, self.height))
        {
            return Err(c"xr10-2p-bo-bounds");
        }
        if chroma && !self.chroma_valid() {
            return Err(c"ycc-2p-bo-bounds");
        }
        if self.handle == target {
            return Err(c"tex-alias-dst");
        }
        if self.mip != 0
            && (self.normalized == 0
                || self.linear == 0
                || chroma
                || self.fmt == XR10_2P
                || self.next_width == 0
                || self.next_height == 0
                || self.next_pitch < self.next_width.wrapping_mul(bpp)
                || self.next_offset & 3 != 0
                || !self.fits(self.next_offset, self.next_pitch, self.next_height))
        {
            return Err(c"tex-level-bounds");
        }
        Ok(())
    }
}
