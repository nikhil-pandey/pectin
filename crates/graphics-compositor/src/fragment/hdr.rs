//! QuartzCore's ordered, quarter-weight HDR backdrop taps.
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment};
use crate::compositor::RGBA16F_RAW;
use crate::texture::Level;

impl<'a> Builder<'a> {
    fn round_half_even(self, x: Def<'a>) -> Def<'a> {
        self.f2f32(self.f2f16_rtne(x))
    }

    fn half_away_at_ties(self, value: Def<'a>) -> Def<'a> {
        let b = self;
        let exponent = b.iand_imm(b.ushr_imm(value, 23), 255);
        let bounded = b.umin(b.umax(exponent, b.imm_int(102)), b.imm_int(113));
        let midpoint = b.ishl(b.imm_int(1), b.isub(b.imm_int(125), bounded));
        let significand = b.ior_imm(b.iand_imm(value, 0x7fffff), 0x800000);
        let discard = b.bit_and(significand, b.iadd_imm(b.ishl_imm(midpoint, 1), -1));
        let inside = b.ult(b.iadd_imm(exponent, -102), b.imm_int(41));
        let bump = b.iand(inside, b.ieq(midpoint, discard));
        b.round_half_even(b.iadd(value, b.b2i32(bump)))
    }

    // At these measured half-texel coordinates the sampler truncates four
    // values to 17 fractional bits at their shared maximum exponent.
    fn hdr_half_texel(self, level: Level<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self;
        let left = b.iadd_imm(x, -1);
        let top = b.iadd_imm(y, -1);
        let taps =
            [(left, top), (x, top), (left, y), (x, y)].map(|(u, v)| level.fetch(u, v, false));
        let magnitude = |a| b.iand_imm(a, 0x7fffffff);
        let pair = |x, y| b.umax(magnitude(x), magnitude(y));
        let maximum = b.umax(pair(taps[0], taps[1]), pair(taps[2], taps[3]));
        let finite = b.ult(maximum, b.imm_int(0x7f800000));
        let exponent = b.umin(
            b.umax(b.ushr_imm(maximum, 23), b.imm_int(103)),
            b.imm_int(142),
        );
        let scale = b.ishl_imm(b.isub(b.imm_int(271), exponent), 23);
        // Preserve IEEE infinities and NaNs without converting them to integers.
        let special = b.fadd(b.fadd(taps[0], taps[1]), b.fadd(taps[2], taps[3]));
        let zero = b.imm_float(0.0);
        let aligned = taps.map(|sample| b.bcsel(finite, sample, zero));
        let fixed = aligned.map(|value| b.f2i32(b.fmul(value, scale)));
        let sum = b.iadd(b.iadd(fixed[0], fixed[1]), b.iadd(fixed[2], fixed[3]));
        let unscale = b.ishl_imm(b.iadd_imm(exponent, -19), 23);
        let interpolated = b.half_away_at_ties(b.fmul(b.i2f32(sum), unscale));
        b.bcsel(finite, interpolated, special)
    }

    fn hdr_quarter(self, uv: Def<'a>) -> Def<'a> {
        let b = self;
        let level = b.base_level(RGBA16F_RAW);
        let [x, y] = [0, 1].map(|i| b.f2i32(b.ffloor(b.fadd_imm(b.channel(uv, i), 0.5))));
        let sum = b.sum_taps(
            c"hdr_backdrop_tap",
            c"hdr_backdrop_sum",
            |k| b.ige_imm(k, 4),
            |k, sum| {
                let sx = b.iadd(
                    x,
                    b.bcsel(b.ieq_imm(b.iand_imm(k, 1), 0), b.imm_int(-1), b.imm_int(1)),
                );
                let sy = b.iadd(
                    y,
                    b.bcsel(b.ieq_imm(b.iand_imm(k, 2), 0), b.imm_int(1), b.imm_int(-1)),
                );
                let sample = b.hdr_half_texel(level, sx, sy);
                // The half accumulator is narrowed after every quarter-weight tap.
                b.round_half_even(b.fadd(b.load(sum), b.fmul_imm(sample, 0.25)))
            },
        );
        let out = b.load(sum);
        let nan = b.ult(b.imm_int(0x7f800000), b.iand_imm(out, 0x7fffffff));
        b.bcsel(nan, b.imm_int(0x7fc00000), out)
    }
}

impl<'a> Fragment<'a> {
    pub(super) fn hdr_backdrop(&self) -> Def<'a> {
        let b = self.builder;
        if self.extra() == 0 {
            return b.hdr_quarter(self.uv[0]);
        }
        let rect = b.param(4, b.offsets().copy_rc);
        let pos = b.ffloor(b.fadd_imm(self.uv[1], 0.5));
        let lo = b.fge(pos, b.channels(rect, 3));
        let hi = b.flt(pos, b.channels(rect, 12));
        let pass = b.iand(lo, hi);
        let inside = b.iand(b.pred_channel(pass, 0), b.pred_channel(pass, 1));
        b.if_else(inside, || b.hdr_quarter(self.uv[0]), || b.transparent())
    }
}
