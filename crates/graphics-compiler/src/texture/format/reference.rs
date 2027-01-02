//! Raw memory reference from graphics/compiler/mfcs.c at 5a0441a and
//! the texel branches of lower_instr at 6396074. Keep the original shader
//! emission order, including the intermediate channels on the write path.
use super::{Format, Kind};
use crate::sampling_nir::{Builder, Def};
use core::cell::Cell;

pub(crate) mod flush;
mod read;
pub(crate) mod sample;
mod write;

pub(crate) fn integer(format: &Format) -> bool {
    format.integer != 0
}

pub(crate) fn texel_type(format: Option<&Format>) -> u32 {
    match format {
        Some(f) if f.integer != 0 && f.signed != 0 => 34,
        Some(f) if f.integer != 0 => 36,
        _ => 160,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Memory<'a> {
    pub b: Builder<'a>,
    pub mip_base: u32,
    pub mip_used: Option<&'a Cell<u32>>,
}

impl<'a> Memory<'a> {
    fn mip_slot(self) -> u32 {
        let slot = self.mip_base + self.b.slot();
        let mask = self.mip_used.expect("render mip table");
        mask.set(mask.get() | (1 << slot));
        768 + slot * 256
    }

    // Entry 15 stores the last level. Each compute slot has only 15
    // entries and stores its limit beside the base dimensions.
    fn mip(self, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.b;
        let t = b.slot();
        if let Some(level) = lod.filter(|&l| !b.is_zero(l))
            && (!b.render || (self.mip_used.is_some() && t < 16))
        {
            let clamped = b.umin(level, b.imm_int(14));
            let table = if b.render {
                self.mip_slot()
            } else {
                288 + t * 15 * 16
            };
            let offset = b.iadd_imm(b.ishl_imm(clamped, 4), table.into());
            return b.mip_load(offset);
        }
        let row = b.parameter(16 + 16 * (b.parameter_base + t), 3);
        b.vec4(
            b.channel(row, 0),
            b.channel(row, 1),
            b.channel(row, 2),
            b.imm_int(0),
        )
    }

    fn layers(self, volume: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.b;
        let t = b.slot();
        let mut count = if b.render {
            b.channel(b.parameter(16 + 16 * (b.parameter_base + t), 4), 3)
        } else {
            b.parameter(4128 + 16 * t, 1)
        };
        count = b.umax(count, b.imm_int(1));
        if let Some(level) = lod.filter(|&level| volume && !b.is_zero(level)) {
            let last = if b.render {
                if self.mip_used.is_none() || t >= 16 {
                    return count;
                }
                b.parameter(self.mip_slot() + 15 * 16, 1)
            } else {
                b.channel(b.parameter(16 + 16 * t, 4), 3)
            };
            let clamped = b.umin(b.umin(level, last), b.imm_int(14));
            count = b.umax(b.ushr(count, clamped), b.imm_int(1));
        }
        count
    }

    fn layer_offset(
        self,
        base: Def<'a>,
        layer: Option<Def<'a>>,
        mut height: Def<'a>,
        pitch: Def<'a>,
    ) -> Def<'a> {
        let Some(layer) = layer else { return base };
        let b = self.b;
        if matches!(b.format().kind, Kind::Bc) {
            height = b.ushr_imm(b.iadd_imm(height, 3), 2);
        }
        b.iadd(base, b.imul(layer, b.imul(height, pitch)))
    }

    pub fn levels(self) -> Def<'a> {
        let b = self.b;
        if !b.render {
            let param = b.parameter(16 + 16 * (b.parameter_base + b.slot()), 4);
            return b.iadd_imm(b.channel(param, 3), 1);
        }
        if self.mip_used.is_some() && b.slot() < 16 {
            b.iadd_imm(b.parameter(self.mip_slot() + 15 * 16, 1), 1)
        } else {
            b.imm_int(1)
        }
    }

    // GLSL dimensions 0..3 are 1D, 2D, 3D and cube. The query's vector
    // width is fixed by the independently constructed instruction.
    pub fn size(self, dim: u32, array: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.b;
        let size = self.mip(lod);
        let width = b.channel(size, 0);
        let height = (dim != 0).then(|| b.channel(size, 1));
        let layers = (dim == 2 || array).then(|| {
            let n = self.layers(dim == 2, lod);
            if dim == 3 { b.udiv_imm(n, 6) } else { n }
        });
        match (height, layers) {
            (None, None) => width,
            (Some(y), None) | (None, Some(y)) => b.vec2(width, y),
            (Some(y), Some(z)) => b.vec3(width, y, z),
        }
    }

    pub fn read(
        self,
        dim: u32,
        array: bool,
        coord: Def<'a>,
        lod: Option<Def<'a>>,
        multisample: bool,
    ) -> Def<'a> {
        let b = self.b;
        let mp = self.mip(if multisample { None } else { lod });
        let w = b.channel(mp, 0);
        let h = b.channel(mp, 1);
        let pitch = b.channel(mp, 2);
        let mut base = b.channel(mp, 3);
        let (inside, pixel) = if multisample {
            let sample = lod.unwrap_or_else(|| b.imm_int(0));
            let x = b.channel(coord, 0);
            let y = b.channel(coord, 1);
            let inside = b.iand(b.iand(b.ult(x, w), b.ult(y, h)), b.ult_imm(sample, 4));
            let x = b.umin(x, b.iadd_imm(w, u64::MAX));
            let y = b.umin(y, b.iadd_imm(h, u64::MAX));
            let sample = b.iand_imm(sample, 3);
            let sx = b.iadd(b.ishl_imm(x, 1), b.iand_imm(sample, 1));
            let sy = b.iadd(b.ishl_imm(y, 1), b.ushr_imm(sample, 1));
            (inside, self.fetch(sx, sy, b.ishl_imm(w, 1), pitch, base))
        } else {
            let x = b.channel(coord, 0);
            let y = if dim == 0 {
                b.imm_int(0)
            } else {
                b.channel(coord, 1)
            };
            let layer = (dim == 2 || array).then(|| b.channel(coord, if dim == 0 { 1 } else { 2 }));
            let mut inside = b.iand(
                b.ult(x, w),
                if dim == 0 {
                    b.imm_bool(true)
                } else {
                    b.ult(y, h)
                },
            );
            if let Some(layer) = layer {
                inside = b.iand(inside, b.ult(layer, self.layers(dim == 2, lod)));
            }
            let x = b.imin(b.imax(x, b.imm_int(0)), b.iadd_imm(w, u64::MAX));
            let y = if dim == 0 {
                y
            } else {
                b.imin(b.imax(y, b.imm_int(0)), b.iadd_imm(h, u64::MAX))
            };
            if let Some(layer) = layer {
                let index = b.umin(layer, b.iadd_imm(self.layers(dim == 2, lod), u64::MAX));
                base = self.layer_offset(base, Some(index), h, pitch);
            }
            (inside, self.fetch(x, y, w, pitch, base))
        };
        let result = b.bcsel(inside, pixel, b.imm_vec4(0., 0., 0., 0.));
        if b.swizzle == 0 {
            return result;
        }
        let [r, g, blue, a] = b.swizzle.to_le_bytes().map(|s| match s {
            0 => b.imm_int(0),
            1 if b.format().integer != 0 => b.imm_int(1),
            1 => b.imm_float(1.),
            2..=5 => b.channel(result, u32::from(s - 2)),
            _ => b.imm_float(0.),
        });
        b.vec4(r, g, blue, a)
    }
}
