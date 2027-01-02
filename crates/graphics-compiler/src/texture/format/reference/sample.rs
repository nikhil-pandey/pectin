//! Independent memory sampling reference from graphics/compiler/mfcs.c at
//! 5a0441a. Preserve the original order of Mesa instructions, including
//! operands whose values do not affect the final shader after optimization.
use super::{Def, Memory};
use crate::texture::Key;

mod cube;
mod level;

pub(crate) fn key(i: u8) -> Key {
    Key {
        used: 1,
        normalized: (i / 3) % 2,
        min_linear: (i / 2) % 2,
        mag_linear: (i / 4) % 2,
        mip: (i / 2) % 3,
        addr_s: i % 6,
        addr_t: (i + 1) % 6,
        addr_r: (i + 3) % 6,
        border: (i / 6) % 3,
        compare: i % 8,
        lod_min: u16::from(i % 5) * 128,
        lod_max_c: if !i.is_multiple_of(2) { 321 } else { 0 },
        ..Key::default()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Sample<'a> {
    pub memory: Memory<'a>,
    pub key: Key,
    pub op: u32,
    pub dimension: u32,
    pub array_channel: Option<u32>,
    pub component: u32,
    pub coord: Def<'a>,
    pub comparison: Option<Def<'a>>,
    pub level: Option<Def<'a>>,
    pub bias: Option<Def<'a>>,
    pub minimum: Option<Def<'a>>,
    pub offset: Option<Def<'a>>,
}

impl<'a> Sample<'a> {
    fn compare(self, value: Def<'a>) -> Def<'a> {
        let Some(reference) = self.comparison else {
            return value;
        };
        let b = self.memory.b;
        let depth = b.channel(value, 0);
        let accepted = match self.key.compare {
            1 => b.flt(reference, depth),
            2 => b.feq(reference, depth),
            3 => b.fge(depth, reference),
            4 => b.flt(depth, reference),
            5 => b.fneu(reference, depth),
            6 => b.fge(reference, depth),
            7 => b.imm_bool(true),
            _ => b.imm_bool(false),
        };
        let one = b.b2f32(accepted);
        b.vec4(one, one, one, b.imm_float(1.))
    }

    fn layer(self) -> Option<Def<'a>> {
        let b = self.memory.b;
        let index = b.channel(self.coord, self.array_channel?);
        let index = b.f2i32(b.fround_even(b.fmax(index, b.imm_float(0.))));
        let images = self.memory.layers(false, None);
        if self.dimension == 3 {
            let cubes = b.umax(b.udiv_imm(images, 6), b.imm_int(1));
            Some(b.imul_imm(b.umin(index, b.iadd_imm(cubes, u64::MAX)), 6))
        } else {
            Some(b.umin(index, b.iadd_imm(images, u64::MAX)))
        }
    }

    // Apple gather order, beginning at the lower left of the four taps.
    fn gather(self, u: Def<'a>, v: Def<'a>, tap: impl Fn(Def<'a>, Def<'a>) -> Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        let x0 = b.f2i32(b.ffloor(u));
        let y0 = b.f2i32(b.ffloor(v));
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let c = if self.comparison.is_some() {
            0
        } else {
            self.component
        };
        b.vec4(
            b.channel(tap(x0, y1), c),
            b.channel(tap(x1, y1), c),
            b.channel(tap(x1, y0), c),
            b.channel(tap(x0, y0), c),
        )
    }

    // log2 of the larger derivative footprint in texels per pixel.
    fn implicit_lod(self) -> Def<'a> {
        let b = self.memory.b;
        let size = b.u2f32(b.parameter(16 + 16 * (b.parameter_base + b.slot()), 2));
        let normalized = self.key.normalized != 0;
        let (uv, scale) = match self.dimension {
            3 => {
                let [_, s, t] = self.direction();
                (b.vec2(s, t), size)
            }
            2 => {
                let uv = b.trim(self.coord, 3);
                let depth = b.u2f32(self.memory.layers(true, None));
                let scale = if normalized {
                    b.vec3(b.channel(size, 0), b.channel(size, 1), depth)
                } else {
                    b.imm_vec3(1., 1., 1.)
                };
                (uv, scale)
            }
            dim => {
                let coord = if dim == 0 {
                    b.channel(self.coord, 0)
                } else {
                    b.trim(self.coord, 2)
                };
                let scale = if !normalized {
                    b.imm_float(1.)
                } else if dim == 0 {
                    b.channel(size, 0)
                } else {
                    size
                };
                (coord, scale)
            }
        };
        let dx = b.fmul(b.ddx(uv), scale);
        let dy = b.fmul(b.ddy(uv), scale);
        let rho2 = b.fmax(b.fdot(dx, dx), b.fdot(dy, dy));
        b.fmul_imm(b.flog2(rho2), 0.5)
    }

    fn sample_level(self, linear: bool, lod: Option<Def<'a>>) -> Def<'a> {
        match self.dimension {
            2 => self.volume(linear, lod),
            3 => self.cube(linear, lod, self.layer()),
            _ => self.plane(linear, lod, self.layer()),
        }
    }

    fn filtered(self, min: f32, max: f32) -> Def<'a> {
        let b = self.memory.b;
        let mut lod = match self.op {
            2 => self.level,
            0 | 1 if b.render => Some(self.implicit_lod()),
            _ => None,
        };
        if let Some(bias) = self.bias {
            lod = Some(lod.map_or(bias, |l| b.fadd(l, bias)));
        }
        if let Some(minimum) = self.minimum {
            lod = Some(b.fmax(lod.unwrap_or_else(|| b.imm_float(0.)), minimum));
        }
        let clamped = match lod {
            Some(l) => b.fmin(b.fmax(l, b.imm_float(min)), b.imm_float(max)),
            None => b.imm_float(min),
        };
        let mut first = None;
        let mut next = None;
        match self.key.mip {
            // The lower mip wins exact half-level ties.
            1 if lod.is_some() || min >= 0.5 => {
                first = Some(b.f2u32(b.fmax(b.fceil(b.fadd_imm(clamped, -0.5)), b.imm_float(0.))));
            }
            2 if lod.is_some() || min > 0. => {
                let floor = b.ffloor(clamped);
                let level = b.f2u32(floor);
                first = Some(level);
                let higher = b.iadd_imm(level, 1);
                let mut fraction = b.fsub(clamped, floor);
                // Only explicit mip blends are quantized to 1/64.
                if self.op == 2 {
                    fraction = b.fmul_imm(b.ffloor(b.fmul_imm(fraction, 64.)), 1. / 64.);
                }
                next = Some((higher, fraction));
            }
            _ => (),
        }
        let levels = |filter| {
            let linear = filter != 0;
            let low = self.sample_level(linear, first);
            if let Some((higher, fraction)) = next {
                b.flrp(low, self.sample_level(linear, Some(higher)), fraction)
            } else {
                low
            }
        };
        let mag = self.key.mag_linear;
        let minify = self.key.min_linear;
        if minify == mag {
            levels(mag)
        } else if lod.is_none() {
            levels(if min > 0. { minify } else { mag })
        } else {
            b.bcsel(b.flt(b.imm_float(0.), clamped), levels(minify), levels(mag))
        }
    }

    pub(crate) fn emit(mut self) -> Def<'a> {
        let b = self.memory.b;
        let min = f32::from(self.key.lod_min) / 256.;
        let max = f32::from(4095 - self.key.lod_max_c) / 256.;
        if self.op == 9 {
            let lod = if b.render {
                self.implicit_lod()
            } else {
                b.imm_float(0.)
            };
            let clamped = b.fmin(b.fmax(lod, b.imm_float(min)), b.imm_float(max));
            let last = b.i2f32(b.iadd_imm(self.memory.levels(), u64::MAX));
            return b.vec2(b.fmin(b.fmax(clamped, b.imm_float(0.)), last), lod);
        }
        // Integer formats never blend texels or levels.
        if b.format().integer != 0 {
            self.key.min_linear = 0;
            self.key.mag_linear = 0;
            if self.key.mip == 2 {
                self.key.mip = 1;
            }
        }
        match (self.op, self.dimension) {
            (10, 3) => self.gather_cube(),
            (10, _) => self.gather_plane(),
            _ => self.filtered(min, max),
        }
    }
}
