//! WindowServer kernels implemented by known compositor draws. Adapted from
//! graphics/metal/device.m and graphics/compositor/mfws_glue.inc at 82e4070.
#![forbid(unsafe_code)]

use crate::copy::{self, Draw, Surfaces, Vertices};
use crate::kernel_ffi::affine;
use crate::surface::Format;
use crate::vertex::half;

pub(crate) mod backdrop;

// MFWS_OP_* in graphics/compositor/mfws.h. Zero declines this kernel.
const COPY: i32 = 19;
const DOWNSAMPLE: i32 = 21;
const BLUR: i32 = 22;
const HDR: i32 = 23;

// The encoder uses stricter bounds than IEEE isFinite.
fn finite(x: f32) -> bool {
    x > -3.0e38 && x < 3.0e38
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    NativeOnly,
    Clear,
    Capture,
    Downsample,
    Hdr,
    Blur,
    Unknown,
}

#[repr(C)]
pub(crate) struct Kernel {
    pub kind: Kind,
    pub mode: i32,
    pub blend: bool,
}

impl Kernel {
    pub(crate) fn classify(name: &[u8]) -> Self {
        use Kind::*;
        let mut result = Self {
            kind: Unknown,
            mode: 0,
            blend: false,
        };
        result.kind = match name {
            b"compute_clear" => Clear,
            b"variable_blur_copy_base_mip_compute" => NativeOnly,
            _ if name.starts_with(b"variable_blur_downsample_compute") => NativeOnly,
            b"Kbds_TimgXh_Isrc" | b"Kbds_TimgXhu_Isrc" => Capture,
            b"Kbds_TimgBsovXh_Isrc" => {
                result.blend = true;
                Capture
            }
            b"Kbdsd_TimgXhu_Isrc" => Hdr,
            _ if name.starts_with(b"Kbdsd_TimgXh_Isrc") => Downsample,
            b"blur_copy_compute" => Blur,
            _ => {
                let Some((mode, final_pass)) = blur_mode(name) else {
                    return result;
                };
                result.mode = mode;
                result.blend = final_pass;
                Blur
            }
        };
        result
    }

    pub(crate) fn bind(
        &self,
        textures: &Textures,
        primary: usize,
        taps: usize,
    ) -> Option<Surfaces> {
        use Kind::*;
        // Ordinary capture checks the target lock at the second availability
        // probe, even on an empty intersection. The other kernels check here.
        if textures.locked && self.kind != Capture {
            return None;
        }
        match self.kind {
            Capture | Downsample if primary >= 64 => {}
            Blur if primary >= 184 => {}
            Hdr if primary >= 84 && taps >= 52 && backdrop::eligible(textures) => {}
            _ => return None,
        }
        let source = Format::from_metal(textures.source_pixel, false)?;
        let target = Format::from_metal(textures.target_pixel, true)?;
        if ![source, target]
            .iter()
            .all(|f| matches!(f, Format::Bgra | Format::Rgba16Float))
        {
            return None;
        }
        Some(Surfaces {
            source: source as i32,
            target: target as i32,
            tint: self.kind == Capture && textures.tint,
        })
    }
}

fn blur_mode(name: &[u8]) -> Option<(i32, bool)> {
    let (narrow, mut suffix) = match name.strip_prefix(b"narrow_blur_") {
        Some(number) => (true, number),
        None => (false, name.strip_prefix(b"downsample_")?),
    };
    let mut n = 0i32;
    while let Some((&digit @ b'0'..=b'9', rest)) = suffix.split_first() {
        n = n.wrapping_mul(10).wrapping_add(i32::from(digit - b'0'));
        suffix = rest;
    }
    let final_pass = match suffix {
        b"_compute_final" => true,
        b"_compute" => false,
        _ => return None,
    };
    let mode = match (narrow, n) {
        (true, 3..=64) => ((n + 1) / 4).min(8),
        (false, 2..=64) => 100 + n,
        _ => return None,
    };
    Some((mode, final_pass))
}

#[repr(C)]
pub(crate) struct Textures {
    pub source_size: [usize; 2],
    pub target_size: [usize; 2],
    pub source_pixel: usize,
    pub target_pixel: usize,
    pub grid: [usize; 3],
    pub group: [usize; 3],
    pub locked: bool,
    pub tint: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Plan {
    pub draw: Draw,
    pub operation: i32,
    pub mode: i32,
    pub divide_alpha: i32,
    pub exposure: f32,
    pub offsets: [f32; 8],
    pub weights: [f32; 4],
    pub empty: bool,
    pub needs_clean: bool,
}

pub(crate) struct Capture {
    pub offset: [i32; 2],
    pub transform: [f32; 4],
    pub limits: [i32; 4],
}

#[derive(Default)]
pub(crate) struct Taps {
    pub offsets: [f32; 8],
    pub weights: [f32; 4],
    pub mode: i32,
}

impl Capture {
    fn clip(&self, size: [usize; 2]) -> [i32; 4] {
        let mut clip = self.limits;
        for axis in 0..2 {
            clip[axis] = clip[axis].max(0);
            let limit = clip[axis + 2];
            if limit <= clip[axis] || limit > size[axis] as i32 {
                clip[axis + 2] = size[axis] as i32;
            }
        }
        clip
    }

    fn sample(&self, clip: [i32; 4]) -> [f32; 4] {
        core::array::from_fn(|index| {
            let axis = index % 2;
            let point = clip[index].wrapping_add(self.offset[axis]) as f32 - 0.5;
            affine(self.transform[axis], self.transform[axis + 2], point)
        })
    }

    pub(crate) fn copy(
        self,
        surfaces: Surfaces,
        size: [usize; 2],
        clamp: [f32; 4],
        blend: bool,
    ) -> Option<(Plan, Vertices)> {
        if !self.transform.into_iter().all(finite) || !clamp.into_iter().all(finite) {
            return None;
        }
        let clip = self.clip(size);
        let xy = clip.map(|n| n as f32);
        let unit = self.offset == [0; 2]
            && (self.transform[2] - 1.0).abs() < 1e-3
            && (self.transform[3] - 1.0).abs() < 1e-3;
        let uv = if unit {
            core::array::from_fn(|i| xy[i] + self.transform[i % 2])
        } else {
            self.sample(clip)
        };
        let plan = Plan {
            operation: COPY,
            draw: surfaces.draw(clip, clamp, if unit { 3 } else { 4 }, i32::from(blend), 6),
            empty: clip[2].wrapping_sub(clip[0]) <= 0 || clip[3].wrapping_sub(clip[1]) <= 0,
            ..Plan::default()
        };
        Some((plan, copy::vertices(xy, uv, [0.0; 4])))
    }

    pub(crate) fn downsample(
        self,
        surfaces: Surfaces,
        textures: &Textures,
        taps: impl FnOnce() -> Option<Taps>,
    ) -> Option<(Plan, Vertices)> {
        if !self.transform.into_iter().all(finite) {
            return None;
        }
        let taps = taps();
        let edge = match &taps {
            Some(t) if t.offsets.into_iter().all(finite) && t.weights.into_iter().all(finite) => {
                if t.mode == 1 {
                    1
                } else {
                    2
                }
            }
            _ => 0,
        };
        // Invalid taps disable filtering but their copied values stay in the
        // descriptor. Only a missing block supplies zeroes.
        let mut taps = taps.unwrap_or_default();
        let clip = self.clip(textures.target_size);
        if clip[0] >= clip[2] || clip[1] >= clip[3] {
            return Some(empty(DOWNSAMPLE));
        }
        let size = textures.source_size.map(|v| v as f32);
        for (i, offset) in taps.offsets.iter_mut().enumerate() {
            *offset *= size[i % 2];
        }
        let mut uv = self.sample(clip);
        for (i, coordinate) in uv.iter_mut().enumerate() {
            *coordinate *= size[i % 2];
        }
        let plan = Plan {
            operation: DOWNSAMPLE,
            draw: surfaces.draw(clip, [0.0; 4], edge, 0, 6),
            offsets: taps.offsets,
            weights: taps.weights,
            ..Plan::default()
        };
        Some((plan, copy::vertices(clip.map(|n| n as f32), uv, [0.0; 4])))
    }
}

fn empty(operation: i32) -> (Plan, Vertices) {
    (
        Plan {
            operation,
            empty: true,
            ..Plan::default()
        },
        [[0.0; 10]; 6],
    )
}

pub(crate) struct Blur {
    pub rect: [i32; 4],
    pub settings: [u16; 2],
    pub scale: [f32; 2],
    pub bias: [f32; 2],
    pub transform: [f32; 4],
    pub size: [f32; 2],
    pub outside: u8,
    pub blend: u32,
}

impl Blur {
    pub(crate) fn plan(
        self,
        kernel: &Kernel,
        surfaces: Surfaces,
        size: [usize; 2],
    ) -> (Plan, Vertices) {
        let div = half(self.settings[0], false);
        let exposure = half(self.settings[1], false);
        let [width, height] = size.map(|v| v as i32);
        if width <= 0 || height <= 0 {
            return empty(BLUR);
        }
        let clip = [0, 0, width, height];
        let xy = clip.map(|n| n as f32);
        let uv = core::array::from_fn(|i| {
            let axis = i % 2;
            let value = affine(self.bias[axis], xy[i], self.scale[axis]);
            // Keep the intermediate first in the ARM64 multiply, including
            // the selected payload when both multipliers are NaNs.
            affine(self.transform[axis + 2], self.transform[axis], value) * self.size[axis]
        });
        let draw = surfaces.draw(
            clip,
            self.rect.map(|n| n as f32),
            i32::from(self.outside != 0),
            i32::from(kernel.blend && self.blend == 3),
            6,
        );
        let narrow = (1..=8).contains(&kernel.mode);
        let plan = Plan {
            operation: BLUR,
            draw,
            mode: kernel.mode,
            divide_alpha: i32::from(narrow && finite(div) && div != 0.0),
            exposure: if finite(exposure) && exposure != 0.0 {
                exposure
            } else {
                1.0
            },
            ..Plan::default()
        };
        (plan, copy::vertices(xy, uv, xy))
    }
}
