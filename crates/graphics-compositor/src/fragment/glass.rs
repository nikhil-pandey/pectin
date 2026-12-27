//! Analytic and texture-backed Liquid Glass fragment effects.
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment};

impl<'a> Builder<'a> {
    fn frost(self, rim: Def<'a>, coverage: Def<'a>) -> Def<'a> {
        let b = self;
        let alpha = b.fmul(b.fadd_imm(b.fmul_imm(rim, 0.30), 0.16), coverage);
        b.unorm8(b.to_u8(alpha))
    }

    fn glass_face(self, white: Def<'a>, rgb: Def<'a>, lift: Def<'a>, alpha: Def<'a>) -> Def<'a> {
        let b = self;
        let face = b.fsat(b.fadd(rgb, b.fmul(b.fsub(white, rgb), lift)));
        b.with_alpha(b.fmul(face, alpha), alpha)
    }

    fn glass_matrix(self) -> [Def<'a>; 3] {
        [0, 16, 32].map(|offset| self.param(4, self.offsets().glass_cm + offset))
    }
}

impl<'a> Fragment<'a> {
    // Light tint inside the rounded rectangle with a brighter one-pixel rim.
    pub(super) fn glass(&self) -> Def<'a> {
        let b = self.builder;
        let shape = b.param(4, b.offsets().glass);
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        let radius = b.channel(shape, 2);
        let qx = b.fsub(b.fabs(u), b.fsub(b.channel(shape, 0), radius));
        let qy = b.fsub(b.fabs(v), b.fsub(b.channel(shape, 1), radius));
        let zero = b.imm_float(0.0);
        let ox = b.fmax(qx, zero);
        let oy = b.fmax(qy, zero);
        let inside = b.fmin(b.fmax(qx, qy), zero);
        let distance = b.fsub(b.fadd(b.fsqrt(b.squared_length(ox, oy)), inside), radius);
        let pixel = b.fmax(b.fmax(b.footprint(u), b.footprint(v)), b.imm_float(1e-3));
        let coverage = b.fsat(b.fsub(b.imm_float(0.5), b.fdiv(distance, pixel)));
        let rim = b.fmax(
            b.fsub(self.one, b.fabs(b.fadd_imm(b.fdiv(distance, pixel), 1.0))),
            zero,
        );
        let valid = b.ine_imm(b.channel(shape, 3), 0);
        let coverage = b.bcsel(valid, coverage, self.one);
        let rim = b.bcsel(valid, rim, zero);
        b.splat(b.frost(rim, coverage))
    }

    pub(super) fn glass_texture(&self) -> Def<'a> {
        let b = self.builder;
        let sdf = self.sample(1);
        let size = b.param(4, b.offsets().tex + 32);
        let span = |i| {
            b.fmul(
                b.footprint(b.channel(self.uv[1], i)),
                b.channel(size, i + 2),
            )
        };
        let pixel = b.fmax(b.fmax(span(0), span(1)), b.imm_float(0.5));
        let distance = b.fdiv(b.channel(sdf, 0), pixel);
        let coverage = b.fmul(
            b.fsat(b.fsub(b.imm_float(0.5), distance)),
            b.fsat(b.channel(sdf, 3)),
        );
        let rim = b.fsat(b.fsub(self.one, b.fabs(b.fadd(distance, self.one))));
        let white = b.imm_vec3(1.0, 1.0, 1.0);
        let backdrop = self.extra() & 1 != 0;
        let matrix = self.extra() & 2 != 0;
        if backdrop {
            b.if_else(
                b.fgt_imm(coverage, 0.0),
                || {
                    let rgb = self.glass_backdrop();
                    let (rgb, lift) = if matrix {
                        (self.tint_backdrop(rgb), b.fmul_imm(rim, 0.22))
                    } else {
                        (rgb, b.fadd_imm(b.fmul_imm(rim, 0.25), 0.12))
                    };
                    b.glass_face(white, rgb, lift, coverage)
                },
                || b.transparent(),
            )
        } else if matrix {
            let [r, g, blue] = b.glass_matrix();
            let opacity = b.param(1, b.offsets().glass_op);
            let bias = b.fsat(b.vec3(b.channel(r, 3), b.channel(g, 3), b.channel(blue, 3)));
            let lift = b.fmul_imm(rim, 0.25);
            let alpha = b.fmul(coverage, b.fmax(opacity, b.imm_float(0.35)));
            let face = b.glass_face(white, bias, lift, alpha);
            let fallback = b.frost(rim, coverage);
            b.bcsel(b.fgt_imm(opacity, 0.0), face, b.splat(fallback))
        } else {
            b.splat(b.frost(rim, coverage))
        }
    }

    fn glass_backdrop(&self) -> Def<'a> {
        let b = self.builder;
        let size = b.param(4, b.offsets().tex);
        let du = b.fdiv(b.imm_float(1.5), b.channel(size, 2));
        let dv = b.fdiv(b.imm_float(1.5), b.channel(size, 3));
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        let count = b.param(1, b.offsets().cs_n);
        let center = self.sample(0);
        // Loop over the four diagonal taps to keep QPU code size small.
        let sum = b.sum_taps(
            c"gt_k",
            c"gt_s4",
            |k| b.ige(k, count),
            |k, sum| {
                let su = b.bcsel(b.ine_imm(b.iand_imm(k, 1), 0), b.fadd(u, du), b.fsub(u, du));
                let sv = b.bcsel(b.ine_imm(b.iand_imm(k, 2), 0), b.fadd(v, dv), b.fsub(v, dv));
                let sample = self.sample_at(0, b.vec2(su, sv));
                b.fadd(b.load(sum), sample)
            },
        );
        let background = b.fadd(b.fmul_imm(center, 0.4), b.fmul_imm(b.load(sum), 0.15));
        let alpha = b.channel(background, 3);
        let unpremultiply = b.iand(b.fgt_imm(alpha, 1e-4), b.flt_imm(alpha, 0.999));
        let rgb = b.channels(background, 7);
        b.bcsel(
            unpremultiply,
            b.fdiv(rgb, b.fmax(alpha, b.imm_float(1e-4))),
            rgb,
        )
    }

    fn tint_backdrop(&self, rgb: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let matrix = b.glass_matrix();
        let params = b.param(2, b.offsets().glass_op);
        let opacity = b.fmax(b.channel(params, 0), b.imm_float(0.0));
        let color = if self.extra() & 4 != 0 {
            let complement = b.channel(params, 1);
            let component = |i, weight| b.fmul_imm(b.channel(rgb, i), weight);
            let luma = b.fadd(
                b.fadd(component(0, 0.212646), component(1, 0.715332)),
                component(2, 0.0722046),
            );
            let scale = b.fsat(b.fsub(self.one, b.fmul(luma, complement)));
            let gain = b.fadd(self.one, b.fmul_imm(b.fsub(self.one, scale), 0.300049));
            let gray = b.fmul(scale, luma);
            let gray = b.vec3(gray, gray, gray);
            b.fadd(gray, b.fmul(b.fsub(b.fmul(rgb, scale), gray), gain))
        } else {
            rgb
        };
        let [r, g, blue] =
            matrix.map(|row| b.fadd(b.fdot3(b.channels(row, 7), color), b.channel(row, 3)));
        b.fadd(rgb, b.fmul(b.fsub(b.vec3(r, g, blue), rgb), opacity))
    }
}
