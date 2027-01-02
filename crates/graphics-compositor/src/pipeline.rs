//! Stable pipeline keys, compiler selection and compositor cache lookup.
#![forbid(unsafe_code)]

use crate::compositor::{RGBA16F, RGBA16F_RAW, XR10, XR10_1P, XR10_2P};
use crate::stage::{BLUR, COPY_CLAMP, CS_BLUR, CS_CAP_DS, GLASS_TEX, HDR_BACKDROP_QUARTER, VBLUR};

#[cfg(test)]
mod tests;

// NDC xy, two pairs of texture coordinates and the vertex color.
pub(crate) const COMPONENTS: [u8; 3] = [2, 4, 4];

pub(crate) const PROGRAM_OPS: u32 = 6;
pub(crate) const TONE: u32 = 31; // MFWS_CP_TONE in mfws.h, applied before linearization.

// The compositor has no texture-backed curve or cube instructions.
pub(crate) fn program_supported(program: u32) -> bool {
    (0..PROGRAM_OPS).all(|i| matches!((program >> (5 * i)) & 31, 0..=6 | 13..=17 | 20 | TONE))
}

#[derive(Default)]
#[repr(C)]
pub struct Pipeline {
    pub(crate) op: i32,
    pub(crate) inputs: [u32; 2],
    pub(crate) formats: [u32; 2],
    pub(crate) linear: [u32; 2],
    pub(crate) target: i32,
    pub(crate) hardware_blend: u32,
    pub(crate) shader_blend: u32,
    pub(crate) texture_fn: u32,
    pub(crate) taps: i32,
    pub(crate) divide_alpha: u32,
    pub(crate) symmetry: u32,
    pub(crate) variable: [f32; 4],
    pub(crate) edge: u32,
    pub(crate) trim: u32,
    pub(crate) copy: [f32; 4],
    pub(crate) size: [u32; 2],
    pub(crate) glass_matrix: u32,
    pub(crate) glass_complement: f32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Pipeline>() == 112 && align_of::<Pipeline>() == 4);
    assert!(offset_of!(Pipeline, op) == 0);
    assert!(offset_of!(Pipeline, inputs) == 4);
    assert!(offset_of!(Pipeline, formats) == 12);
    assert!(offset_of!(Pipeline, linear) == 20);
    assert!(offset_of!(Pipeline, target) == 28);
    assert!(offset_of!(Pipeline, hardware_blend) == 32);
    assert!(offset_of!(Pipeline, shader_blend) == 36);
    assert!(offset_of!(Pipeline, texture_fn) == 40);
    assert!(offset_of!(Pipeline, taps) == 44);
    assert!(offset_of!(Pipeline, divide_alpha) == 48);
    assert!(offset_of!(Pipeline, symmetry) == 52);
    assert!(offset_of!(Pipeline, variable) == 56);
    assert!(offset_of!(Pipeline, edge) == 72);
    assert!(offset_of!(Pipeline, trim) == 76);
    assert!(offset_of!(Pipeline, copy) == 80);
    assert!(offset_of!(Pipeline, size) == 96);
    assert!(offset_of!(Pipeline, glass_matrix) == 104);
    assert!(offset_of!(Pipeline, glass_complement) == 108);
};

impl Pipeline {
    fn extra(&self) -> u32 {
        match self.op {
            BLUR => self.divide_alpha | (self.symmetry << 1),
            VBLUR => {
                let [factor, r, g, b] = self.variable;
                let divisor = if factor == 2.0 {
                    2
                } else {
                    u32::from(factor == 1.0)
                };
                divisor | (u32::from(r > 0.0 || g > 0.0 || b > 0.0) << 2)
            }
            COPY_CLAMP => {
                let [w, h] = self.size;
                if self.trim != 0
                    && self.copy == [0.0, 0.0, w.wrapping_sub(1) as f32, h.wrapping_sub(1) as f32]
                {
                    5
                } else {
                    self.edge & 7
                }
            }
            GLASS_TEX => {
                u32::from(self.inputs[0] == crate::stage::TEX as u32)
                    | (self.glass_matrix << 1)
                    | (u32::from(self.glass_matrix != 0 && self.glass_complement > 0.0) << 2)
            }
            CS_CAP_DS => self.edge & 3,
            HDR_BACKDROP_QUARTER => self.edge,
            CS_BLUR => {
                let mode = match self.taps {
                    0 => 0,
                    ..=8 => 1,
                    n if n & 1 != 0 => 2,
                    _ => 3,
                };
                mode | self.divide_alpha << 2
            }
            _ => 0,
        }
    }

    // This base key also contributes to the picture hash. Texture programs,
    // the mip flags and the tiled blur flag belong only in the pipeline cache.
    pub fn key(&self) -> u64 {
        let xr = matches!(self.target, XR10 | XR10_1P | XR10_2P);
        self.op as u64
            | u64::from(self.inputs[0]) << 5
            | u64::from(self.inputs[1]) << 10
            | u64::from(self.formats[0]) << 15
            | u64::from(self.linear[0]) << 19
            | u64::from(self.formats[1]) << 20
            | u64::from(self.linear[1]) << 24
            | u64::from(self.hardware_blend) << 25
            | u64::from(xr) << 26
            | u64::from(self.shader_blend) << 27
            | u64::from(self.texture_fn) << 31
            | u64::from(self.extra()) << 35
            | u64::from(self.target == RGBA16F) << 40
            | u64::from(self.target == XR10_2P) << 41
            | u64::from(self.target == XR10_1P) << 42
    }
}

// A zero slot ends the dense table. Program zero is never inserted.
fn program_id(table: &mut [u32; 31], program: u32) -> u64 {
    if program != 0 {
        for (index, slot) in table.iter_mut().enumerate() {
            if *slot == program || *slot == 0 {
                *slot = program;
                return index as u64 + 1;
            }
        }
    }
    0
}

pub(crate) fn program_index(key: u64, slot: usize) -> Option<usize> {
    // Zero means no color program. IDs 1 through 31 address the dense table.
    let id = (key >> (47 + 5 * slot)) & 31;
    (id as usize).checked_sub(1)
}

pub(crate) fn programs(table: &[u32; 31], key: u64) -> [u32; 2] {
    [0, 1].map(|slot| program_index(key, slot).map_or(0, |index| table[index]))
}

pub(crate) fn copy_trim(op: i32, edge: u32, format: i32, disabled: impl FnOnce() -> bool) -> bool {
    op == COPY_CLAMP && edge & 7 == 1 && format == RGBA16F_RAW && !disabled()
}

// Only the two-plane linear filter assumes a plain Y′CbCr conversion
// matrix. Inspect its active coefficients and diagnostic switch lazily.
pub(crate) fn video_texels(
    [width, height]: [u32; 2],
    [chroma_width, chroma_height]: [u32; 2],
    pitch: u32,
    matrix: impl Fn(usize) -> f32,
    disabled: impl FnOnce() -> bool,
) -> bool {
    width < 8
        || height < 2
        || chroma_width < 3
        || chroma_height < 3
        || matrix(0) != matrix(4)
        || matrix(0) != matrix(8)
        || matrix(1) != 0.0
        || matrix(10) != 0.0
        || pitch & 3 != 0
        || disabled()
}

#[repr(C)]
pub(crate) struct Texture {
    pub(crate) program: u32,
    pub(crate) next_mix: f32,
    pub(crate) clamp: bool,
    pub(crate) texels: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Texture>() == 12 && align_of::<Texture>() == 4);
    assert!(offset_of!(Texture, program) == 0 && offset_of!(Texture, next_mix) == 4);
    assert!(offset_of!(Texture, clamp) == 8 && offset_of!(Texture, texels) == 9);
};

pub(crate) fn texture_keys(
    table: &mut [u32; 31],
    stages: &crate::stage::Stages,
    source: impl Fn(usize, i32) -> Texture,
) -> (u64, u32) {
    let mut key = 0;
    let mut blocks = 0;
    for (slot, format) in stages.textures() {
        let texture = source(slot, format);
        let id = program_id(table, texture.program);
        // A full table drops the program and its parameter block together.
        blocks += u32::from(id != 0);
        key |= (id << (47 + 5 * slot))
            | u64::from(id != 0 && texture.clamp) << (57 + slot)
            | u64::from(texture.texels) << 59
            | u64::from(texture.next_mix > 0.0) << (61 + slot);
    }
    (key, blocks)
}

pub(crate) const ONEPASS: u64 = 1 << 60;
pub(crate) const CACHE_SIZE: usize = 1024;

#[repr(C)]
pub(crate) struct CacheSlot {
    tried: bool,
    ok: bool,
    key: u64,
}

use crate::v3d::PipelineTarget as Target;

pub(crate) struct CompilePlan {
    pub(crate) components: [u8; 3],
    pub(crate) target: Target,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<CacheSlot>() == 16 && align_of::<CacheSlot>() == 8);
    assert!(offset_of!(CacheSlot, tried) == 0);
    assert!(offset_of!(CacheSlot, ok) == 1);
    assert!(offset_of!(CacheSlot, key) == 8);
};

impl CompilePlan {
    fn new(key: u64) -> Self {
        // The copy pipeline has its own complete key. Two-plane XR also
        // carries the ordinary XR bit, so select the MRT compiler first.
        let target = if key == ONEPASS {
            Target::OnePass
        } else if key & (1 << 41) != 0 {
            Target::Xr10TwoPlane
        } else if key & (1 << 26) != 0 {
            Target::Xr10
        } else if key & (1 << 25) != 0 {
            Target::Blend
        } else {
            Target::Color
        };
        Self {
            components: COMPONENTS,
            target,
        }
    }
}

// Only the cache metadata crosses the ABI. Native pipelines stay at stable
// addresses for the lifetime of all draws that refer to them.
pub(crate) fn cached_pipeline(
    slots: &mut [CacheSlot; CACHE_SIZE],
    key: u64,
    compile: impl FnOnce(u32, CompilePlan) -> bool,
) -> Option<u32> {
    let hash = (key.wrapping_mul(11_400_714_819_323_198_485) >> 54) as usize;
    for step in 0..CACHE_SIZE {
        let index = (hash + step) & (CACHE_SIZE - 1);
        let slot = &mut slots[index];
        if slot.tried && slot.key != key {
            continue;
        }
        if !slot.tried {
            // Cache failed compilations as well. A hit never recompiles.
            slot.tried = true;
            slot.key = key;
            slot.ok = compile(index as u32, CompilePlan::new(key));
        }
        return slot.ok.then_some(index as u32);
    }
    None
}
