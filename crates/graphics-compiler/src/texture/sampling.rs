//! Emit raw-memory samples and gathers for the compute and render compilers.
#![forbid(unsafe_code)]

mod cube;

use super::{CUBE, Key, ONE_D, THREE_D};
use crate::sampling_nir::{Builder, Def, Pred};

const MIRROR_CLAMP: u8 = 1;
const REPEAT: u8 = 2;
const MIRROR_REPEAT: u8 = 3;
const CLAMP_ZERO: u8 = 4;
const CLAMP_BORDER: u8 = 5;

#[derive(Clone, Copy)]
pub(super) struct Sample<'a> {
    pub(super) builder: Builder<'a>,
    pub(super) coord: Def<'a>,
    pub(super) offset: Option<Def<'a>>,
    pub(super) comparison: Option<Def<'a>>,
    pub(super) lod: Option<Def<'a>>,
    pub(super) bias: Option<Def<'a>>,
    pub(super) minimum: Option<Def<'a>>,
    pub(super) sampler: Key,
    pub(super) dimension: u8,
    pub(super) array_channel: u8,
    pub(super) component: u8,
    pub(super) offset_channels: u8,
    pub(super) explicit_lod: bool,
    pub(super) implicit_lod: bool,
    pub(super) gather: bool,
    pub(super) query: bool,
}

#[derive(Clone, Copy)]
struct Level<'a> {
    width: Def<'a>,
    height: Def<'a>,
    pitch: Def<'a>,
    base: Def<'a>,
}

impl<'a> Builder<'a> {
    // Apply the shader minimum first. The sampler maximum wins if bounds cross.
    pub(super) fn clamp_lod(self, key: Key, lod: Def<'a>) -> Def<'a> {
        self.fmin(
            self.fmax(lod, self.imm_float(key.min_lod())),
            self.imm_float(key.max_lod()),
        )
    }

    // Always return an address inside the image, even when the border wins.
    fn address(self, mut i: Def<'a>, n: Def<'a>, mode: u8) -> (Def<'a>, Pred<'a>) {
        let b = self;
        let last = b.iadd_imm(n, u64::MAX);
        let mut inside = b.imm_bool(true);
        match mode {
            REPEAT | MIRROR_REPEAT => {
                let period = if mode == REPEAT { n } else { b.ishl_imm(n, 1) };
                let r = b.irem(i, period);
                let r = b.bcsel(b.ilt_imm(r, 0), b.iadd(r, period), r);
                if mode == REPEAT {
                    return (r, inside);
                }
                let reflected = b.bcsel(b.ige(r, n), b.isub(b.iadd_imm(period, u64::MAX), r), r);
                return (reflected, inside);
            }
            MIRROR_CLAMP => i = b.bcsel(b.ilt_imm(i, 0), b.isub(b.imm_int(-1), i), i),
            CLAMP_ZERO | CLAMP_BORDER => inside = b.iand(b.ige_imm(i, 0), b.ilt(i, n)),
            _ => {}
        }
        (b.imin(b.imax(i, b.imm_int(0)), last), inside)
    }

    // Keep the float-to-int conversion defined for huge or NaN coordinates.
    fn bounded(self, v: Def<'a>) -> Def<'a> {
        self.fmin(self.fmax(v, self.imm_float(-1e7)), self.imm_float(1e7))
    }

    fn floor_int(self, v: Def<'a>) -> Def<'a> {
        self.f2i32(self.ffloor(v))
    }

    fn bilinear(
        self,
        u: Def<'a>,
        v: Def<'a>,
        one_d: bool,
        tap: impl Fn(Def<'a>, Def<'a>) -> Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let fu = b.ffloor(u);
        let fv = b.ffloor(v);
        let au = b.fsub(u, fu);
        let av = b.fsub(v, fv);
        let x0 = b.f2i32(fu);
        let y0 = b.f2i32(fv);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        if one_d {
            return b.flrp(tap(x0, b.imm_int(0)), tap(x1, b.imm_int(0)), au);
        }
        let t00 = tap(x0, y0);
        let t10 = tap(x1, y0);
        let t01 = tap(x0, y1);
        let t11 = tap(x1, y1);
        b.flrp(b.flrp(t00, t10, au), b.flrp(t01, t11, au), av)
    }
}

impl<'a> Sample<'a> {
    fn border(&self, sampler: Key) -> Def<'a> {
        let b = self.builder;
        let border = sampler.addr_s == CLAMP_BORDER || sampler.addr_t == CLAMP_BORDER;
        let white = border && sampler.border == 2;
        let opaque = white || (border && sampler.border == 1) || !b.format().has_alpha();
        if b.format().is_integer() {
            let rgb = i32::from(white);
            b.imm_ivec4(rgb, rgb, rgb, i32::from(opaque))
        } else {
            let rgb = if white { 1.0 } else { 0.0 };
            b.imm_vec4(rgb, rgb, rgb, if opaque { 1.0 } else { 0.0 })
        }
    }

    // Apple GPUs compare each depth texel before filtering. MTLCompareFunction
    // compares the reference on the left and the sampled depth on the right.
    fn compare(&self, value: Def<'a>) -> Def<'a> {
        let Some(reference) = self.comparison else {
            return value;
        };
        let b = self.builder;
        let depth = b.channel(value, 0);
        let pass = match self.sampler.compare {
            1 => b.flt(reference, depth),
            2 => b.feq(reference, depth),
            3 => b.fge(depth, reference),
            4 => b.flt(depth, reference),
            5 => b.fneu(reference, depth),
            6 => b.fge(reference, depth),
            7 => b.imm_bool(true),
            _ => b.imm_bool(false),
        };
        let one = b.b2f32(pass);
        b.vec4(one, one, one, b.imm_float(1.0))
    }

    fn texel(&self, level: Level<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        // 4:2:2 formats clamp to the edge under clamp_to_zero and
        // clamp_to_border on Apple GPUs (r2/host/g422_oracle).
        let mode = |address| {
            if b.format().is_subsampled() && matches!(address, CLAMP_ZERO | CLAMP_BORDER) {
                0
            } else {
                address
            }
        };
        let (x, in_x) = b.address(x, level.width, mode(self.sampler.addr_s));
        let (y, in_y) = b.address(y, level.height, mode(self.sampler.addr_t));
        let value = b.fetch(x, y, level.width, level.pitch, level.base);
        self.compare(b.bcsel(b.iand(in_x, in_y), value, self.border(self.sampler)))
    }

    // Arrays clamp the rounded index to the available images. Each cube
    // occupies six consecutive images, beginning at 6 * index.
    fn layer(&self) -> Option<Def<'a>> {
        if self.array_channel == 0 {
            return None;
        }
        let b = self.builder;
        let cube = self.dimension == CUBE;
        let index = b.channel(self.coord, if cube { 3 } else { self.array_channel.into() });
        let index = b.f2i32(b.fround_even(b.fmax(index, b.imm_float(0.0))));
        let images = b.layers(false, None);
        let count = if cube {
            b.umax(b.udiv_imm(images, 6), b.imm_int(1))
        } else {
            images
        };
        let clamped = b.umin(index, b.iadd_imm(count, u64::MAX));
        Some(if cube {
            b.imul_imm(clamped, 6)
        } else {
            clamped
        })
    }

    // Metal offsets count texels of the level being read, before filtering
    // and address modes. A 1D texture has a single row centred at 0.5.
    fn position(&self, level: Level<'a>) -> (Def<'a>, Def<'a>) {
        let b = self.builder;
        let one_d = self.dimension == ONE_D;
        let mut u = b.channel(self.coord, 0);
        let mut v = if one_d {
            b.imm_float(0.5)
        } else {
            b.channel(self.coord, 1)
        };
        if self.sampler.normalized != 0 {
            u = b.fmul(u, b.u2f32(level.width));
            if !one_d {
                v = b.fmul(v, b.u2f32(level.height));
            }
        }
        if let Some(off) = self.offset {
            u = b.fadd(u, b.i2f32(b.channel(off, 0)));
            if !one_d && self.offset_channels > 1 {
                v = b.fadd(v, b.i2f32(b.channel(off, 1)));
            }
        }
        (u, v)
    }

    fn image(&self, linear: bool, lod: Option<Def<'a>>, layer: Option<Def<'a>>) -> Def<'a> {
        let b = self.builder;
        let one_d = self.dimension == ONE_D;
        let mip = b.mip(lod);
        let width = b.channel(mip, 0);
        let height = if one_d {
            b.imm_int(1)
        } else {
            b.channel(mip, 1)
        };
        let pitch = b.channel(mip, 2);
        let base = b.offset(b.channel(mip, 3), layer, b.channel(mip, 1), pitch);
        let level = Level {
            width,
            height,
            pitch,
            base,
        };
        let (u, v) = self.position(level);
        let u = b.bounded(u);
        let v = b.bounded(v);
        if !linear {
            return self.texel(level, b.floor_int(u), b.floor_int(v));
        }
        b.bilinear(b.fadd_imm(u, -0.5), b.fadd_imm(v, -0.5), one_d, |x, y| {
            self.texel(level, x, y)
        })
    }

    fn volume(&self, linear: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.builder;
        let depth = b.layers(true, lod);
        let mode = self.sampler.addr_r;
        let mut border = self.sampler;
        if mode == CLAMP_BORDER {
            border.addr_s = CLAMP_BORDER;
        }
        let mut r = b.channel(self.coord, 2);
        if self.sampler.normalized != 0 {
            r = b.fmul(r, b.u2f32(depth));
        }
        if let Some(off) = self.offset
            && self.offset_channels > 2
        {
            r = b.fadd(r, b.i2f32(b.channel(off, 2)));
        }
        r = b.bounded(r);
        if !linear {
            let (z, inside) = b.address(b.floor_int(r), depth, mode);
            return b.bcsel(
                inside,
                self.image(false, lod, Some(z)),
                self.compare(self.border(border)),
            );
        }
        r = b.fadd_imm(r, -0.5);
        let floor = b.ffloor(r);
        let weight = b.fsub(r, floor);
        let z = b.f2i32(floor);
        let (z0, in0) = b.address(z, depth, mode);
        let (z1, in1) = b.address(b.iadd_imm(z, 1), depth, mode);
        let outside = self.compare(self.border(border));
        let v0 = b.bcsel(in0, self.image(true, lod, Some(z0)), outside);
        let v1 = b.bcsel(in1, self.image(true, lod, Some(z1)), outside);
        b.flrp(v0, v1, weight)
    }

    // Apple's gather order around the bilinear footprint, including cube faces.
    fn gather_taps(
        &self,
        u: Def<'a>,
        v: Def<'a>,
        tap: impl Fn(Def<'a>, Def<'a>) -> Def<'a>,
    ) -> Def<'a> {
        let b = self.builder;
        let x0 = b.floor_int(u);
        let y0 = b.floor_int(v);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let c = if self.comparison.is_some() {
            0
        } else {
            self.component.into()
        };
        b.vec4(
            b.channel(tap(x0, y1), c),
            b.channel(tap(x1, y1), c),
            b.channel(tap(x1, y0), c),
            b.channel(tap(x0, y0), c),
        )
    }

    fn gather_2d(&self) -> Def<'a> {
        let b = self.builder;
        let mip = b.mip(None);
        let width = b.channel(mip, 0);
        let height = b.channel(mip, 1);
        let pitch = b.channel(mip, 2);
        let base = b.offset(b.channel(mip, 3), self.layer(), height, pitch);
        let level = Level {
            width,
            height,
            pitch,
            base,
        };
        let (u, v) = self.position(level);
        self.gather_taps(
            b.bounded(b.fadd_imm(u, -0.5)),
            b.bounded(b.fadd_imm(v, -0.5)),
            |x, y| self.texel(level, x, y),
        )
    }

    // Fragment derivatives measure the larger footprint in texels per pixel.
    // For cubes take derivatives on the face selected by the direction.
    fn implicit_lod(&self) -> Def<'a> {
        let b = self.builder;
        let size = b.u2f32(b.size());
        let normalized = self.sampler.normalized != 0;
        let (uv, scale) = match self.dimension {
            CUBE => {
                let (_, s, t) = self.cube_face();
                (b.vec2(s, t), size)
            }
            THREE_D => {
                let uv = b.trim(self.coord, 3);
                let depth = b.u2f32(b.layers(true, None));
                let scale = if normalized {
                    b.vec3(b.channel(size, 0), b.channel(size, 1), depth)
                } else {
                    b.imm_vec3(1.0, 1.0, 1.0)
                };
                (uv, scale)
            }
            ONE_D => (
                b.channel(self.coord, 0),
                if normalized {
                    b.channel(size, 0)
                } else {
                    b.imm_float(1.0)
                },
            ),
            _ => (
                b.trim(self.coord, 2),
                if normalized { size } else { b.imm_float(1.0) },
            ),
        };
        let dx = b.fmul(b.ddx(uv), scale);
        let dy = b.fmul(b.ddy(uv), scale);
        let rho2 = b.fmax(b.fdot(dx, dx), b.fdot(dy, dy));
        b.fmul_imm(b.flog2(rho2), 0.5)
    }

    fn level(&self, linear: bool, lod: Option<Def<'a>>) -> Def<'a> {
        match self.dimension {
            THREE_D => self.volume(linear, lod),
            CUBE => self.cube(linear, lod),
            _ => self.image(linear, lod, self.layer()),
        }
    }

    fn filtered(&self) -> Def<'a> {
        let b = self.builder;
        let mut lod = if self.implicit_lod {
            Some(self.implicit_lod())
        } else {
            self.lod
        };
        if let Some(bias) = self.bias {
            lod = Some(lod.map_or(bias, |l| b.fadd(l, bias)));
        }
        if let Some(minimum) = self.minimum {
            lod = Some(b.fmax(lod.unwrap_or_else(|| b.imm_float(0.0)), minimum));
        }
        let min = self.sampler.min_lod();
        let clamped = lod.map_or_else(|| b.imm_float(min), |l| b.clamp_lod(self.sampler, l));
        let mut first = None;
        let mut blend = None;
        match self.sampler.mip {
            // Nearest mip filtering selects the lower level on exact ties.
            1 if lod.is_some() || min >= 0.5 => {
                let nearest = b.fceil(b.fadd_imm(clamped, -0.5));
                first = Some(b.f2u32(b.fmax(nearest, b.imm_float(0.0))));
            }
            2 if lod.is_some() || min > 0.0 => {
                let floor = b.ffloor(clamped);
                let level = b.f2u32(floor);
                let next = b.iadd_imm(level, 1);
                let mut fraction = b.fsub(clamped, floor);
                // Only explicit mip blends are quantized to 1/64.
                if self.explicit_lod {
                    fraction = b.fmul_imm(b.ffloor(b.fmul_imm(fraction, 64.0)), 1.0 / 64.0);
                }
                first = Some(level);
                blend = Some((next, fraction));
            }
            _ => {}
        }
        let levels = |linear| {
            let color = self.level(linear, first);
            match blend {
                Some((next, weight)) => b.flrp(color, self.level(linear, Some(next)), weight),
                None => color,
            }
        };
        let minify = self.sampler.min_linear;
        let magnify = self.sampler.mag_linear;
        if minify == magnify {
            levels(magnify != 0)
        } else if lod.is_none() {
            levels(if min > 0.0 { minify != 0 } else { magnify != 0 })
        } else {
            b.bcsel(
                b.flt(b.imm_float(0.0), clamped),
                levels(minify != 0),
                levels(magnify != 0),
            )
        }
    }

    pub(crate) fn lower(mut self) -> Def<'a> {
        let b = self.builder;
        if self.query {
            // A query returns both the clamped and the computed LOD. Kernels
            // lack derivatives and can issue a query without a bound format.
            let lod = if self.implicit_lod {
                self.implicit_lod()
            } else {
                b.imm_float(0.0)
            };
            let clamped = b.clamp_lod(self.sampler, lod);
            let last = b.i2f32(b.iadd_imm(b.levels(), u64::MAX));
            return b.vec2(b.fmin(b.fmax(clamped, b.imm_float(0.0)), last), lod);
        }
        if b.format().is_integer() {
            // Integer formats select the nearest texel of the nearest level.
            self.sampler.min_linear = 0;
            self.sampler.mag_linear = 0;
            if self.sampler.mip == 2 {
                self.sampler.mip = 1;
            }
        }
        if self.gather {
            if self.dimension == CUBE {
                self.gather_cube()
            } else {
                self.gather_2d()
            }
        } else {
            self.filtered()
        }
    }
}
