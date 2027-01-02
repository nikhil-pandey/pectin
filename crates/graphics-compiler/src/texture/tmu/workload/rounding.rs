//! Bias linear V3D filtering by half of an eight-bit fractional step.
//! Nearest sampling keeps exact texel edges.
use super::Selection;
use crate::sampling_nir::{Alu, Def};

impl Selection {
    fn minimum(self) -> f32 {
        f32::from(self.key.lod_min) / 256.
    }
    fn maximum(self) -> f32 {
        f32::from(4095 - self.key.lod_max_c) / 256.
    }

    fn clamp<'a>(self, b: Alu<'a>, lod: Def<'a>) -> Def<'a> {
        let lod = b.fmax(lod, b.imm_float(self.minimum()));
        b.fmin(lod, b.imm_float(self.maximum()))
    }

    pub(crate) fn quantized<'a>(self, b: Alu<'a>, lod: Def<'a>) -> Def<'a> {
        let lod = self.clamp(b, lod);
        b.fmul_imm(b.ffloor(b.fmul_imm(lod, 64.)), 1. / 64.)
    }

    fn bias<'a>(self, b: Alu<'a>, mut size: Def<'a>, lod: Option<Def<'a>>) -> Def<'a> {
        if self.key.mip != 0 {
            if let Some(lod) = lod {
                let lod = self.clamp(b, lod);
                let mut lod = b.fmax(lod, b.imm_float(0.));
                if self.key.mip == 1 {
                    lod = b.fadd_imm(lod, 0.5);
                }
                let level = b.imin(b.f2i32(b.ffloor(lod)), b.imm_int(15));
                size = b.imax(b.ishr(size, level), b.imm_int(1));
            } else {
                let min = self.minimum().max(0.);
                let max = self.maximum().max(0.);
                let (low, high) = if self.key.mip == 1 {
                    (
                        ((min.min(max) - 0.5).ceil().max(0.)) as i32,
                        ((max - 0.5).ceil().max(0.)) as i32,
                    )
                } else {
                    // Any fractional part blends in the next level.
                    let low = min.min(max).floor() as i32;
                    (
                        low,
                        if min.min(max) == max && max == max.floor() {
                            low
                        } else {
                            -1
                        },
                    )
                };
                if low == high && low > 0 {
                    size = b.imax(b.ishr_imm(size, low.min(15) as u32), b.imm_int(1));
                }
            }
        }
        b.frcp(b.fmul_imm(b.i2f32(b.trim(size, 2)), 512.))
    }

    pub(crate) fn rounded<'a>(
        self,
        b: Alu<'a>,
        coord: Def<'a>,
        components: u32,
        size: Option<Def<'a>>,
        lod: Option<Def<'a>>,
    ) -> Def<'a> {
        let bias = match size {
            Some(size) => self.bias(b, size, lod),
            None => b.imm_float(1. / 512.),
        };
        let xy = b.fadd(b.trim(coord, 2), bias);
        let x = b.channel(xy, 0);
        let y = b.channel(xy, 1);
        match components {
            2 => b.vec2(x, y),
            3 => b.vec3(x, y, b.channel(coord, 2)),
            4 => b.vec4(x, y, b.channel(coord, 2), b.channel(coord, 3)),
            _ => unreachable!(),
        }
    }
}
