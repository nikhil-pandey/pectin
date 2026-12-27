//! Rounded shadows and signed-distance fields (distance, normal x/y, alpha).
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment, stage};

impl<'a> Builder<'a> {
    // Rounded shadows and soft rims use the same polynomial over [-2, 2].
    // The rim doubles the coverage before evaluating the last term.
    fn gaussian_terms(self, h: Def<'a>) -> (Def<'a>, Def<'a>) {
        let b = self;
        let e = b.fadd_imm(b.fmul_imm(h, 4.0), -2.0);
        let e2 = b.fmul(e, e);
        let q = b.fadd_imm(b.fmul_imm(e2, 0.0029545), -0.0344543);
        let q = b.fadd_imm(b.fmul(q, e2), 0.1682129);
        let q = b.fadd_imm(b.fmul(q, e2), -0.5605469);
        (q, e)
    }

    pub(super) fn rounded_shadow(self, u: Def<'a>, v: Def<'a>, offset: u32) -> Def<'a> {
        let b = self;
        let k0 = b.param(4, offset);
        let k1 = b.param(4, offset + 16);
        let x = b.fabs(u);
        let y = b.fabs(v);
        let radius = b.fsqrt(b.squared_length(x, y));
        let min = b.fmin(x, y);
        let max = b.fmax(x, y);
        let t = b.fsat(b.bcsel(b.flt_imm(max, 1e-12), b.imm_float(0.0), b.fdiv(min, max)));
        let t2 = b.fmul(t, t);
        let mut poly = b.channel(k0, 0);
        for i in 1..4 {
            poly = b.fadd(b.fmul(poly, t), b.channel(k0, i));
        }
        poly = b.fadd(b.fmul(poly, t), b.channel(k1, 0));
        let distance = b.fsub(b.fadd_imm(radius, -1.0), b.fmul(b.fmul(radius, t2), poly));
        let smooth = b.fmul(b.fsub(b.imm_float(3.0), b.fmul_imm(t, 2.0)), t2);
        let gain = b.fadd(b.fmul(smooth, b.channel(k1, 2)), b.channel(k1, 1));
        let h = b.fsat(b.fadd_imm(b.fmul_imm(b.fmul(distance, gain), 0.25), 0.5));
        let (q, e) = b.gaussian_terms(h);
        b.fsat(b.fadd_imm(b.fmul(q, e), 0.5))
    }

    fn rectangle_sdf(self, u: Def<'a>, v: Def<'a>) -> Def<'a> {
        let b = self;
        let shape = b.param(4, b.offsets().st);
        let transform = b.param(4, b.offsets().st + 16);
        let zero = b.imm_float(0.0);
        let one = b.imm_float(1.0);
        let ax = b.fabs(u);
        let ay = b.fabs(v);
        let sx = b.bcsel(b.fge_imm(u, 0.0), one, b.imm_float(-1.0));
        let sy = b.bcsel(b.fge_imm(v, 0.0), one, b.imm_float(-1.0));
        let qx = b.fsub(ax, b.channel(shape, 0));
        let qy = b.fsub(ay, b.channel(shape, 1));
        let horizontal = b.flt(qy, qx);
        let distance = b.fmax(qx, qy);
        let dx = b.bcsel(horizontal, one, zero);
        let dy = b.bcsel(horizontal, zero, one);
        let nx = b.fmul(dx, sx);
        let ny = b.fmul(dy, sy);

        // Interpolate the face and rounded normals, then transform the result.
        let normalize = |x, y| {
            let len2 = b.squared_length(x, y);
            let inv = b.bcsel(b.fgt_imm(len2, 0.0), b.fdiv(one, b.fsqrt(len2)), one);
            (b.fmul(x, inv), b.fmul(y, inv))
        };
        let height = b.channel(shape, 1);
        let y = b.bcsel(
            b.fneu(height, zero),
            b.fdiv(b.fmul(b.channel(shape, 0), v), height),
            v,
        );
        let (rx, ry) = normalize(u, y);
        let round = b.channel(shape, 3);
        let (nx, ny) = normalize(b.flrp(nx, rx, round), b.flrp(ny, ry, round));
        let row = |i| {
            b.fadd(
                b.fmul(b.channel(transform, i), nx),
                b.fmul(b.channel(transform, i + 1), ny),
            )
        };
        b.vec4(distance, row(0), row(2), one)
    }

    // The rim and diffuse highlight use the L1 derivative width.
    fn fwidth(self, x: Def<'a>) -> Def<'a> {
        self.fadd(self.fabs(self.ddx(x)), self.fabs(self.ddy(x)))
    }

    fn rim_coverage(
        self,
        distance: Def<'a>,
        pixel: Def<'a>,
        width: Def<'a>,
        soft: Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let zero = b.imm_float(0.0);
        let pixel = b.fmax(pixel, b.imm_float(1e-4));
        let edge = |x| b.fsat(b.fadd_imm(b.fdiv(x, pixel), 0.5));
        let a = b.fmul(edge(b.fsub(width, distance)), edge(distance));
        let t = b.bcsel(
            b.fneu(width, zero),
            b.fsat(b.fdiv(b.fsub(distance, b.fmul_imm(pixel, 0.25)), width)),
            zero,
        );
        let (q, e) = b.gaussian_terms(b.fsat(b.fadd_imm(b.fmul_imm(t, 0.5), 0.5)));
        let faded = b.fsat(b.fmul(b.fmul_imm(a, 2.0), b.fadd_imm(b.fmul(q, e), 0.5)));
        b.bcsel(b.fneu(soft, zero), faded, b.fsat(a))
    }

    fn dkf_band(
        self,
        distance: Def<'a>,
        pixel: Def<'a>,
        width: Def<'a>,
        light: Def<'a>,
        threshold: Def<'a>,
        soft: Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let zero = b.imm_float(0.0);
        let one = b.imm_float(1.0);
        let t = b.bcsel(b.fneu(width, zero), b.fsat(b.fdiv(distance, width)), one);
        let hard = b.bcsel(b.flt(t, one), one, zero);
        let fade = b.flrp(hard, b.fsub(one, t), soft);
        let edge = |x| b.fsat(b.fadd_imm(b.fdiv(x, pixel), 0.5));
        let coverage = b.fmul(b.fmul(edge(distance), fade), edge(b.fsub(width, distance)));
        let range = b.fmax(b.fsub(one, threshold), b.imm_float(1e-4));
        b.fmul(coverage, b.fsat(b.fdiv(b.fsub(light, threshold), range)))
    }
}

impl<'a> Fragment<'a> {
    pub(super) fn sdf_sample(&self) -> Def<'a> {
        let b = self.builder;
        let kind = self.kind(0);
        if kind == stage::RSD {
            return b.rectangle_sdf(b.channel(self.uv[0], 0), b.channel(self.uv[0], 1));
        }
        let texel = self.sample(0);
        let decode = |a, i, channel| {
            b.fadd(
                b.fmul(b.channel(a, i), b.channel(texel, channel)),
                b.channel(a, i + 1),
            )
        };
        match kind {
            stage::DFR => {
                let a = b.param(4, b.offsets().st);
                b.vec4(
                    decode(a, 0, 0),
                    decode(a, 2, 1),
                    decode(a, 2, 2),
                    b.imm_float(1.0),
                )
            }
            stage::DFA => {
                let a = b.param(2, b.offsets().st);
                b.vec4(
                    decode(a, 0, 3),
                    b.channel(texel, 1),
                    b.channel(texel, 2),
                    b.imm_float(1.0),
                )
            }
            _ => texel,
        }
    }

    pub(super) fn sdf_rim(&self) -> Def<'a> {
        let b = self.builder;
        let rim = b.param(2, b.offsets().hk);
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        let (distance, pixel) = if self.kind(0) == stage::REF {
            let d = b.fsub(b.fmax(b.fabs(u), b.fabs(v)), self.one);
            (d, b.fwidth(d))
        } else {
            let sample = self.sdf_sample();
            let (u, v) = if self.kind(0) == stage::TEX {
                let size = b.param(2, b.offsets().tex);
                (b.fmul(u, b.channel(size, 0)), b.fmul(v, b.channel(size, 1)))
            } else {
                (u, v)
            };
            let pixel = b.fmul_imm(b.fadd(b.fwidth(u), b.fwidth(v)), 0.5);
            (b.channel(sample, 0), pixel)
        };
        let coverage = b.rim_coverage(distance, pixel, b.channel(rim, 0), b.channel(rim, 1));
        b.demote_if(b.fge(b.imm_float(0.0), coverage));
        b.fmul(self.color, b.splat(coverage))
    }

    pub(super) fn sdf_highlight(&self) -> Def<'a> {
        let b = self.builder;
        let sample = self.sdf_sample();
        let [u0, u1, u2, u3, u4, key, fill] =
            [0, 1, 2, 3, 4, 5, 6].map(|i| b.param(4, b.offsets().hk + i * 16));
        let zero = b.imm_float(0.0);
        let one = self.one;
        let nx = b.channel(sample, 1);
        let ny = b.channel(sample, 2);
        let len = b.fsqrt(b.squared_length(nx, ny));
        let inv = b.bcsel(b.fgt_imm(len, 1e-6), b.fdiv(one, len), zero);
        let scale = b.bcsel(b.fneu(b.channel(u4, 2), zero), inv, one);
        let distance = b.fmul(
            b.fsub(b.fneg(b.channel(sample, 0)), b.channel(u2, 3)),
            scale,
        );
        let light = b.fmul(
            b.fadd(b.fmul(b.channel(u0, 3), nx), b.fmul(b.channel(u1, 0), ny)),
            inv,
        );
        let pixel = b.fmax(b.fwidth(distance), b.imm_float(1e-4));
        let soft = b.channel(u2, 2);
        let h0 = b.dkf_band(
            distance,
            pixel,
            b.channel(u0, 0),
            light,
            b.channel(u0, 1),
            soft,
        );
        let h1 = b.dkf_band(
            distance,
            pixel,
            b.channel(u1, 1),
            b.fneg(light),
            b.channel(u1, 2),
            soft,
        );
        let h2 = b.dkf_band(
            distance,
            pixel,
            b.channel(u3, 0),
            light,
            b.channel(u3, 1),
            one,
        );
        let h3 = b.dkf_band(
            distance,
            pixel,
            b.channel(u3, 3),
            b.fneg(light),
            b.channel(u4, 0),
            one,
        );
        let sum = b.fadd(b.fadd(h0, h1), b.fadd(h2, h3));
        b.demote_if(b.ior(b.flt_imm(sum, 1e-4), b.flt_imm(distance, -5.0)));

        let adjust = |h, params, i| {
            let denominator = b.fsub(
                b.fadd(one, b.channel(params, i)),
                b.fmul(b.channel(params, i), h),
            );
            b.fdiv(h, b.fmax(denominator, b.imm_float(1e-4)))
        };
        let g0 = adjust(h0, u0, 2);
        let g1 = adjust(h1, u1, 3);
        let g2 = adjust(h2, u3, 2);
        let g3 = adjust(h3, u4, 1);
        let key_gain = b.fadd(g0, g2);
        let fill_gain = b.fadd(g1, g3);
        b.fadd(b.fmul(key, key_gain), b.fmul(fill, fill_gain))
    }
}
