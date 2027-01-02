//! Complete fragment shader from mfws.c and mfws_hdr_backdrop.inc at ef59039.
use super::{Binding, VariableKind};
use super::{Def, Reference, values::*};

impl<'a> Reference<'a> {
    fn to_u8(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.f2u32(b.fadd_imm(b.fmul_imm(b.fsat(v), 255.0), 0.5))
    }

    fn q8(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.fmul_imm(b.u2f32(self.to_u8(v)), 1.0 / 255.0)
    }

    pub(super) fn splat(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.vec4(v, v, v, v)
    }

    pub(super) fn with_alpha(&self, rgb: Def<'a>, a: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.vec4(b.channel(rgb, 0), b.channel(rgb, 1), b.channel(rgb, 2), a)
    }

    pub(super) fn key_reads_dst(&self) -> bool {
        let op = self.op();
        if self.xr() || self.blend() != SB_HW || matches!(op, OP_BDS | OP_VCM) {
            return true;
        }
        let second = matches!(
            op,
            OP_MUA | OP_M1A | OP_PNC | OP_BDS | OP_BVC | OP_LRP | OP_ADD
        ) || (op == OP_IMG && self.texfn_id() == TF_MIX);
        let first = !matches!(op, OP_COLOR | OP_GLASS | OP_BLUR | OP_VBLUR)
            && !(op == OP_IMG && self.texfn_id() == TF_CMA);
        (first && self.input(0) == IN_DST) || (second && self.input(1) == IN_DST)
    }

    // At the measured half texel, round a halfway value away from zero.
    fn half_round_away_at_ties(&self, value: Def<'a>) -> Def<'a> {
        let b = self.b;
        let exp = b.iand_imm(b.ushr_imm(value, 23), 255);
        let bounded = b.umin(b.umax(exp, b.imm_int(102)), b.imm_int(113));
        let midpoint = b.ishl(b.imm_int(1), b.isub(b.imm_int(125), bounded));
        let significand = b.ior_imm(b.iand_imm(value, 0x7fffff), 0x800000);
        let discard = b.bit_and(significand, b.iadd_imm(b.ishl_imm(midpoint, 1), -1));
        let inside = b.ult(b.iadd_imm(exp, -102), b.imm_int(41));
        let bump = b.iand(inside, b.ieq(midpoint, discard));
        b.f2f32(b.f2f16_rtne(b.iadd(value, b.b2i32(bump))))
    }

    fn hdr_backdrop_half_texel(
        &self,
        x: Def<'a>,
        y: Def<'a>,
        w: Def<'a>,
        h: Def<'a>,
        pitch: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let fmt = FMT_RGBA16F_RAW;
        let lx = b.iadd_imm(x, -1);
        let ly = b.iadd_imm(y, -1);
        let mut a = self.fetch(0, fmt, lx, ly, [w, h, pitch]);
        let mut c = self.fetch(0, fmt, x, ly, [w, h, pitch]);
        let mut d = self.fetch(0, fmt, lx, y, [w, h, pitch]);
        let mut e = self.fetch(0, fmt, x, y, [w, h, pitch]);
        let max_bits = b.umax(
            b.umax(b.iand_imm(a, 0x7fffffff), b.iand_imm(c, 0x7fffffff)),
            b.umax(b.iand_imm(d, 0x7fffffff), b.iand_imm(e, 0x7fffffff)),
        );
        let source_finite = b.ult(max_bits, b.imm_int(0x7f800000));
        let exp = b.umin(
            b.umax(b.ushr_imm(max_bits, 23), b.imm_int(103)),
            b.imm_int(142),
        );
        let scale = b.ishl_imm(b.isub(b.imm_int(271), exp), 23);
        let special = b.fadd(b.fadd(a, c), b.fadd(d, e));
        let zero = b.imm_float(0.0);
        a = b.bcsel(source_finite, a, zero);
        c = b.bcsel(source_finite, c, zero);
        d = b.bcsel(source_finite, d, zero);
        e = b.bcsel(source_finite, e, zero);
        let a_fixed = b.f2i32(b.fmul(a, scale));
        let c_fixed = b.f2i32(b.fmul(c, scale));
        let d_fixed = b.f2i32(b.fmul(d, scale));
        let e_fixed = b.f2i32(b.fmul(e, scale));
        let sum = b.iadd(b.iadd(a_fixed, c_fixed), b.iadd(d_fixed, e_fixed));
        let unscale = b.ishl_imm(b.iadd_imm(exp, -19), 23);
        let interpolated = self.half_round_away_at_ties(b.fmul(b.i2f32(sum), unscale));
        b.bcsel(source_finite, interpolated, special)
    }

    // The quarter-weighted sum narrows to half precision after each tap.
    fn hdr_backdrop_quarter(&self, uv: Def<'a>) -> Def<'a> {
        let b = self.b;
        let pi = b.param(4, 16);
        let w = b.channel(pi, 0);
        let h = b.channel(pi, 1);
        let pitch = b.channel(pi, 2);
        let x = b.f2i32(b.ffloor(b.fadd_imm(b.channel(uv, 0), 0.5)));
        let y = b.f2i32(b.ffloor(b.fadd_imm(b.channel(uv, 1), 0.5)));
        let index = b.variable(VariableKind::Index, 0, c"hdr_backdrop_tap");
        let acc = b.variable(VariableKind::Sum, 0, c"hdr_backdrop_sum");
        b.store(index, b.imm_int(0));
        b.store(acc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
        b.index_loop(
            index,
            |k| b.ige_imm(k, 4),
            |k| {
                let sx = b.iadd(
                    x,
                    b.bcsel(b.ieq_imm(b.iand_imm(k, 1), 0), b.imm_int(-1), b.imm_int(1)),
                );
                let sy = b.iadd(
                    y,
                    b.bcsel(b.ieq_imm(b.iand_imm(k, 2), 0), b.imm_int(1), b.imm_int(-1)),
                );
                let sample = self.hdr_backdrop_half_texel(sx, sy, w, h, pitch);
                let sum = b.fadd(b.load(acc), b.fmul_imm(sample, 0.25));
                b.store(acc, b.f2f32(b.f2f16_rtne(sum)));
            },
        );
        let out = b.load(acc);
        let nan = b.ult(b.imm_int(0x7f800000), b.iand_imm(out, 0x7fffffff));
        b.bcsel(nan, b.imm_int(0x7fc00000), out)
    }

    pub(super) fn build_fs(&self) {
        let b = self.b;
        if self.key == (1 << 60) {
            let c = b.reference_io(Binding::Result1, false, 4, c"copy");
            b.store(c, self.tlb_dst(false, true, false, false, true));
            return;
        }
        let xr = self.xr();
        let xr2p = self.xr2p();
        let xr1p = self.xr1p();
        let f16 = self.f16();
        // The blur weights can sum above one. Half-float targets keep
        // extended-range samples until after the weighted accumulation.
        let raw_out = matches!(
            self.op(),
            OP_SDF_OUT
                | OP_COPY_CLAMP
                | OP_CS_CAP_DS
                | OP_CS_BLUR
                | OP_BLUR
                | OP_HDR_BACKDROP_QUARTER
        ) || (f16 && self.unb());
        let iu = b.reference_io(Binding::Varying0, true, 4, c"v_uv");
        let ic = b.reference_io(Binding::Varying1, true, 4, c"v_col");
        let o = b.reference_io(Binding::Result0, false, if xr { 1 } else { 4 }, c"color");
        let o1 = xr2p.then(|| b.reference_io(Binding::Result1, false, 1, c"alpha"));
        let uv = b.load(iu);
        let col = b.load(ic);
        let uv0 = b.channels(uv, 0x3);
        let uv1 = b.vec2(b.channel(uv, 2), b.channel(uv, 3));
        let one = b.imm_float(1.0);
        let dst = self
            .key_reads_dst()
            .then(|| self.tlb_dst(xr, f16, xr2p, xr1p, raw_out));
        let ma = b.fmin(b.channel(col, 3), one);
        let mut out;
        match self.op() {
            // Tint the rounded rectangle and keep its brighter one-pixel rim.
            OP_GLASS => {
                let g = b.param(4, OFFSET_GLASS);
                let u = b.channel(uv0, 0);
                let v = b.channel(uv0, 1);
                let gr = b.channel(g, 2);
                let qx = b.fsub(b.fabs(u), b.fsub(b.channel(g, 0), gr));
                let qy = b.fsub(b.fabs(v), b.fsub(b.channel(g, 1), gr));
                let z = b.imm_float(0.0);
                let ox = b.fmax(qx, z);
                let oy = b.fmax(qy, z);
                let input = b.fmin(b.fmax(qx, qy), z);
                let d = b.fsub(
                    b.fadd(b.fsqrt(b.fadd(b.fmul(ox, ox), b.fmul(oy, oy))), input),
                    gr,
                );
                let aa = b.fmax(
                    b.fmax(self.footprint(u), self.footprint(v)),
                    b.imm_float(0.001),
                );
                let mut cov = b.fsat(b.fsub(b.imm_float(0.5), b.fdiv(d, aa)));
                let mut rim = b.fmax(b.fsub(one, b.fabs(b.fadd_imm(b.fdiv(d, aa), 1.0))), z);
                let okg = b.ine_imm(b.channel(g, 3), 0);
                cov = b.bcsel(okg, cov, one);
                rim = b.bcsel(okg, rim, z);
                let a = b.fmul(b.fadd_imm(b.fmul_imm(rim, 0.3), 0.16), cov);
                out = self.splat(self.q8(a));
            }
            // One shader handles all tap counts and their mirror layouts.
            OP_BLUR => {
                let div_a = (self.extra() & 1) != 0;
                let sym = (self.extra() >> 1) & 3;
                let cnt = b.param(1, OFFSET_CS_N);
                let vk = b.variable(VariableKind::Index, 0, c"bl_k");
                let vacc = b.variable(VariableKind::Sum, 0, c"bl_acc");
                b.store(vk, b.imm_int(0));
                b.store(vacc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                b.index_loop(
                    vk,
                    |k| b.ige(k, cnt),
                    |k| {
                        let off = b
                            .indexed_param(2, b.iadd_imm(b.ishl_imm(k, 3), OFFSET_BLUR_OFF as i32));
                        let wk =
                            b.indexed_param(1, b.iadd_imm(b.ishl_imm(k, 2), OFFSET_BLUR_W as i32));
                        let mut c = self.blur_sample(b.fadd(uv0, off));
                        if sym == 1 {
                            c = b.fadd(c, self.blur_sample(b.fsub(uv0, off)));
                        } else {
                            if sym == 2 {
                                let ox = b.channel(off, 0);
                                let oy = b.channel(off, 1);
                                c = b
                                    .fadd(c, self.blur_sample(b.fadd(uv0, b.vec2(ox, b.fneg(oy)))));
                                c = b
                                    .fadd(c, self.blur_sample(b.fadd(uv0, b.vec2(b.fneg(ox), oy))));
                                c = b.fadd(c, self.blur_sample(b.fsub(uv0, off)));
                            }
                        }
                        b.store(vacc, b.fadd(b.load(vacc), b.fmul(c, wk)));
                    },
                );
                let mut acc = b.load(vacc);
                if div_a {
                    let inv = b.fdiv(one, b.fmax(b.channel(acc, 3), b.imm_float(0.001)));
                    acc = b.fmul(acc, inv);
                }
                let edr = b.param(1, OFFSET_BLUR_EDR);
                out = self.with_alpha(b.fmul(b.channels(acc, 0x7), edr), b.channel(acc, 3));
            }
            OP_VBLUR => {
                let ex = self.extra();
                let div = ex & 3;
                let fill = (ex >> 2) & 1 != 0;
                let u0 = b.param(4, OFFSET_VB);
                let u1 = b.param(4, OFFSET_VB + 16);
                let u2 = b.param(4, OFFSET_VB + 32);
                let edr = b.param(1, OFFSET_VB_EDR);
                let mut mx = one;
                let mut my = one;
                if self.input(1) == IN_TEX {
                    let m = self.sample(1, self.format(1), self.linear(1), uv1);
                    mx = if fill {
                        b.channel(m, 0)
                    } else {
                        b.channel(m, 3)
                    };
                    my = if fill {
                        b.channel(m, 1)
                    } else {
                        b.channel(m, 3)
                    };
                }
                let r = b.fmul(b.channel(u0, 0), b.fsat(mx));
                let wy = b.fsat(my);
                let su = b.channel(uv0, 0);
                let sv = b.channel(uv0, 1);
                let mut c = self.vblur_box(su, sv, r);
                if div == 2 {
                    let n = self.vblur_box(su, b.fadd(sv, b.channel(u0, 3)), r);
                    let k = b.fdiv(one, b.fmax(b.channel(n, 3), b.imm_float(0.001)));
                    c = b.fmul(c, k);
                } else {
                    if div == 1 {
                        let k = b.fdiv(one, b.fmax(b.channel(c, 3), b.imm_float(0.001)));
                        c = self.with_alpha(b.fmul(b.channels(c, 0x7), k), one);
                    }
                }
                if fill {
                    let f = self.vblur_box(su, sv, b.channel(u2, 0));
                    let ca = b.channel(c, 3);
                    let ia = b.fdiv(one, b.fmax(ca, b.imm_float(0.0001)));
                    let dk = b.fmul(b.channel(u2, 1), wy);
                    let lt = b.fmul(b.channel(u2, 2), wy);
                    let nm = b.fsat(b.fmul(b.channel(u2, 3), wy));
                    let un = b.fmul(b.channels(c, 0x7), ia);
                    // Recover straight color independently for the padded fill sample.
                    let fa = b.fmax(b.channel(f, 3), b.imm_float(0.0001));
                    let frgb = b.fdiv(b.channels(f, 0x7), fa);
                    let lo = b.fmin(un, frgb);
                    let hi = b.fmax(un, frgb);
                    let wun = b.fsub(one, b.fadd(dk, lt));
                    let mut x = b.fadd(b.fadd(b.fmul(lo, dk), b.fmul(hi, lt)), b.fmul(un, wun));
                    x = b.flrp(x, frgb, nm);
                    c = self.with_alpha(b.fmul(x, ca), ca);
                }
                let fade = b.fsat(b.fadd(b.fmul(b.channel(u1, 2), r), b.channel(u1, 3)));
                out = self.with_alpha(
                    b.fmul(b.channels(c, 0x7), b.fmul(fade, edr)),
                    b.fmul(b.channel(c, 3), fade),
                );
            }
            OP_COPY_CLAMP => {
                let mode = self.extra() & 7;
                let pi = b.param(4, 16);
                let w = b.channel(pi, 0);
                let h = b.channel(pi, 1);
                let pitch = b.channel(pi, 2);
                let rc = b.param(4, OFFSET_COPY_RC);
                let mut u = b.channel(uv0, 0);
                let mut v = b.channel(uv0, 1);
                if mode == 5 {
                    out = self.fetch(
                        0,
                        self.format(0),
                        b.f2i32(b.ffloor(u)),
                        b.f2i32(b.ffloor(v)),
                        [w, h, pitch],
                    );
                } else if mode == 4 {
                    u = b.fmin(b.fmax(u, b.channel(rc, 0)), b.channel(rc, 2));
                    v = b.fmin(b.fmax(v, b.channel(rc, 1)), b.channel(rc, 3));
                    out = self.cs_bilinear(0, self.format(0), u, v, [w, h, pitch]);
                } else {
                    let mut ix;
                    let mut iy;
                    let mut miss = b.imm_bool(false);
                    if mode == 3 {
                        u = b.fmin(b.fmax(u, b.channel(rc, 0)), b.channel(rc, 2));
                        v = b.fmin(b.fmax(v, b.channel(rc, 1)), b.channel(rc, 3));
                        ix = b.f2i32(b.ffloor(u));
                        iy = b.f2i32(b.ffloor(v));
                    } else {
                        ix = b.f2i32(b.ffloor(u));
                        iy = b.f2i32(b.ffloor(v));
                        let rx0 = b.f2i32(b.channel(rc, 0));
                        let ry0 = b.f2i32(b.channel(rc, 1));
                        let rx1 = b.f2i32(b.channel(rc, 2));
                        let ry1 = b.f2i32(b.channel(rc, 3));
                        if mode == 0 {
                            miss = b.ior(
                                b.ior(b.ilt(ix, rx0), b.ilt(rx1, ix)),
                                b.ior(b.ilt(iy, ry0), b.ilt(ry1, iy)),
                            );
                        } else {
                            if mode == 2 {
                                let in_rc = b.iand(
                                    b.iand(b.ige(ix, rx0), b.ige(rx1, ix)),
                                    b.iand(b.ige(iy, ry0), b.ige(ry1, iy)),
                                );
                                let mut mx =
                                    b.bcsel(b.ilt(ix, rx0), b.isub(b.ishl_imm(rx0, 1), ix), ix);
                                mx = b.bcsel(b.ilt(rx1, mx), b.isub(b.ishl_imm(rx1, 1), mx), mx);
                                let mut my =
                                    b.bcsel(b.ilt(iy, ry0), b.isub(b.ishl_imm(ry0, 1), iy), iy);
                                my = b.bcsel(b.ilt(ry1, my), b.isub(b.ishl_imm(ry1, 1), my), my);
                                ix = b.bcsel(in_rc, ix, mx);
                                iy = b.bcsel(in_rc, iy, my);
                            }
                            ix = b.imin(b.imax(ix, rx0), rx1);
                            iy = b.imin(b.imax(iy, ry0), ry1);
                        }
                    }
                    let c = self.fetch_zero(0, self.format(0), ix, iy, [w, h, pitch]);
                    out = b.bcsel(miss, b.imm_vec4(0.0, 0.0, 0.0, 0.0), c);
                }
            }
            // Texture 1 is the signed distance field. Texture 0 is the optional backdrop.
            OP_GLASS_TEX => {
                let has_t0 = (self.extra() & 1) != 0;
                let cm_ok = (self.extra() & 2) != 0;
                let has_mlc = (self.extra() & 4) != 0;
                let sd = self.sample(1, self.format(1), self.linear(1), uv1);
                let pf1 = b.param(4, 32);
                let sx = b.fmul(self.footprint(b.channel(uv1, 0)), b.channel(pf1, 2));
                let sy = b.fmul(self.footprint(b.channel(uv1, 1)), b.channel(pf1, 3));
                let aa = b.fmax(b.fmax(sx, sy), b.imm_float(0.5));
                let d_aa = b.fdiv(b.channel(sd, 0), aa);
                let cov = b.fmul(
                    b.fsat(b.fsub(b.imm_float(0.5), d_aa)),
                    b.fsat(b.channel(sd, 3)),
                );
                let rim = b.fsat(b.fsub(one, b.fabs(b.fadd(d_aa, one))));
                let one3 = b.imm_vec3(1.0, 1.0, 1.0);
                if has_t0 {
                    out = b.if_else(
                        b.fgt_imm(cov, 0.0),
                        || {
                            let pf0 = b.param(4, 0);
                            let du = b.fdiv(b.imm_float(1.5), b.channel(pf0, 2));
                            let dv = b.fdiv(b.imm_float(1.5), b.channel(pf0, 3));
                            let u0 = b.channel(uv0, 0);
                            let v0 = b.channel(uv0, 1);
                            let f0 = self.format(0);
                            let l0 = self.linear(0);
                            let cnt4 = b.param(1, OFFSET_CS_N);
                            let c0 = self.sample(0, f0, l0, uv0);
                            let vk = b.variable(VariableKind::Index, 0, c"gt_k");
                            let vs4 = b.variable(VariableKind::Sum, 0, c"gt_s4");
                            b.store(vk, b.imm_int(0));
                            b.store(vs4, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                            b.index_loop(
                                vk,
                                |k| b.ige(k, cnt4),
                                |k| {
                                    let su = b.bcsel(
                                        b.ine_imm(b.iand_imm(k, 1), 0),
                                        b.fadd(u0, du),
                                        b.fsub(u0, du),
                                    );
                                    let sv = b.bcsel(
                                        b.ine_imm(b.iand_imm(k, 2), 0),
                                        b.fadd(v0, dv),
                                        b.fsub(v0, dv),
                                    );
                                    let ck = self.sample(0, f0, l0, b.vec2(su, sv));
                                    b.store(vs4, b.fadd(b.load(vs4), ck));
                                },
                            );
                            let bg4 = b.fadd(b.fmul_imm(c0, 0.4), b.fmul_imm(b.load(vs4), 0.15));
                            let a0 = b.channel(bg4, 3);
                            let unpre = b.iand(b.fgt_imm(a0, 0.0001), b.flt_imm(a0, 0.999));
                            let rgb0 = b.channels(bg4, 0x7);
                            let mut rgb =
                                b.bcsel(unpre, b.fdiv(rgb0, b.fmax(a0, b.imm_float(0.0001))), rgb0);

                            if cm_ok {
                                let cm0 = b.param(4, OFFSET_GLASS_CM);
                                let cm1 = b.param(4, OFFSET_GLASS_CM + 16);
                                let cm2 = b.param(4, OFFSET_GLASS_CM + 32);
                                let gp = b.param(2, OFFSET_GLASS_OP);
                                let gop = b.fmax(b.channel(gp, 0), b.imm_float(0.0));
                                let mut c = rgb;
                                if has_mlc {
                                    let mlc = b.channel(gp, 1);
                                    let luma = b.fadd(
                                        b.fadd(
                                            b.fmul_imm(b.channel(rgb, 0), 0.212646),
                                            b.fmul_imm(b.channel(rgb, 1), 0.715332),
                                        ),
                                        b.fmul_imm(b.channel(rgb, 2), 0.0722046),
                                    );
                                    let s = b.fsat(b.fsub(one, b.fmul(luma, mlc)));
                                    let k2 = b.fadd(one, b.fmul_imm(b.fsub(one, s), 0.300049));
                                    let sl = b.fmul(s, luma);
                                    let sl3 = b.vec3(sl, sl, sl);
                                    c = b.fadd(sl3, b.fmul(b.fsub(b.fmul(rgb, s), sl3), k2));
                                }
                                let mr =
                                    b.fadd(b.fdot3(b.channels(cm0, 0x7), c), b.channel(cm0, 3));
                                let mg =
                                    b.fadd(b.fdot3(b.channels(cm1, 0x7), c), b.channel(cm1, 3));
                                let mb =
                                    b.fadd(b.fdot3(b.channels(cm2, 0x7), c), b.channel(cm2, 3));
                                let m = b.vec3(mr, mg, mb);
                                rgb = b.fadd(rgb, b.fmul(b.fsub(m, rgb), gop));
                                let rim_lift = b.fmul_imm(rim, 0.22);
                                let frgb = b.fmul(
                                    b.fsat(b.fadd(rgb, b.fmul(b.fsub(one3, rgb), rim_lift))),
                                    cov,
                                );
                                self.with_alpha(frgb, cov)
                            } else {
                                let frost = b.fadd_imm(b.fmul_imm(rim, 0.25), 0.12);
                                let frgb = b.fmul(
                                    b.fsat(b.fadd(rgb, b.fmul(b.fsub(one3, rgb), frost))),
                                    cov,
                                );
                                self.with_alpha(frgb, cov)
                            }
                        },
                        || b.imm_vec4(0.0, 0.0, 0.0, 0.0),
                    );
                } else {
                    if cm_ok {
                        let cm0 = b.param(4, OFFSET_GLASS_CM);
                        let cm1 = b.param(4, OFFSET_GLASS_CM + 16);
                        let cm2 = b.param(4, OFFSET_GLASS_CM + 32);
                        let gop = b.param(1, OFFSET_GLASS_OP);
                        let bias =
                            b.fsat(b.vec3(b.channel(cm0, 3), b.channel(cm1, 3), b.channel(cm2, 3)));
                        let rim_lift = b.fmul_imm(rim, 0.25);
                        let a1 = b.fmul(cov, b.fmax(gop, b.imm_float(0.35)));
                        let c1 = self.with_alpha(
                            b.fmul(
                                b.fsat(b.fadd(bias, b.fmul(b.fsub(one3, bias), rim_lift))),
                                a1,
                            ),
                            a1,
                        );
                        let a2 = self.q8(b.fmul(b.fadd_imm(b.fmul_imm(rim, 0.3), 0.16), cov));
                        out = b.bcsel(b.fgt_imm(gop, 0.0), c1, self.splat(a2));
                    } else {
                        let a = b.fmul(b.fadd_imm(b.fmul_imm(rim, 0.3), 0.16), cov);
                        out = self.splat(self.q8(a));
                    }
                }
            }
            OP_HDR_BACKDROP_QUARTER => {
                if self.extra() != 0 {
                    let rc = b.param(4, OFFSET_COPY_RC);
                    let pos = b.ffloor(b.fadd_imm(uv1, 0.5));
                    let lo = b.fge(pos, b.channels(rc, 3));
                    let hi = b.flt(pos, b.channels(rc, 12));
                    let pass = b.iand(lo, hi);
                    out = b.if_else(
                        b.iand(b.pred_channel(pass, 0), b.pred_channel(pass, 1)),
                        || self.hdr_backdrop_quarter(uv0),
                        || b.imm_vec4(0.0, 0.0, 0.0, 0.0),
                    );
                } else {
                    out = self.hdr_backdrop_quarter(uv0);
                }
            }
            // Capture uses one tap, four weighted taps or sixteen symmetric taps.
            OP_CS_CAP_DS => {
                let mode = self.extra() & 3;
                let f0 = self.format(0);
                let pi = b.param(4, 16);
                let w = b.channel(pi, 0);
                let h = b.channel(pi, 1);
                let pitch = b.channel(pi, 2);
                let u = b.channel(uv0, 0);
                let v = b.channel(uv0, 1);
                if mode == 0 {
                    out = self.cs_bilinear(0, f0, u, v, [w, h, pitch]);
                } else {
                    let cnt = b.param(1, OFFSET_CS_N);
                    let vk = b.variable(VariableKind::Index, 0, c"cap_k");
                    let vacc = b.variable(VariableKind::Sum, 0, c"cap_acc");
                    b.store(vk, b.imm_int(0));
                    b.store(vacc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                    b.index_loop(
                        vk,
                        |k| b.ige(k, cnt),
                        |k| {
                            if mode == 1 {
                                let ov = b.indexed_param(
                                    2,
                                    b.iadd_imm(b.ishl_imm(k, 3), OFFSET_BLUR_OFF as i32),
                                );
                                let wk = b.indexed_param(
                                    1,
                                    b.iadd_imm(b.ishl_imm(k, 2), OFFSET_BLUR_W as i32),
                                );
                                let t = self.cs_bilinear(
                                    0,
                                    f0,
                                    b.fadd(u, b.channel(ov, 0)),
                                    b.fadd(v, b.channel(ov, 1)),
                                    [w, h, pitch],
                                );
                                b.store(vacc, b.fadd(b.load(vacc), b.fmul(t, wk)));
                            } else {
                                let sub = b.iand_imm(k, 3);
                                let qx = b.iand_imm(b.ushr_imm(k, 2), 1);
                                let qy = b.iand_imm(b.ushr_imm(k, 3), 1);
                                let ov = b.indexed_param(
                                    2,
                                    b.iadd_imm(b.ishl_imm(sub, 3), OFFSET_BLUR_OFF as i32),
                                );
                                let dx = b.channel(ov, 0);
                                let dy = b.channel(ov, 1);
                                let sx = b.bcsel(b.ine_imm(qx, 0), b.fsub(u, dx), b.fadd(u, dx));
                                let sy = b.bcsel(b.ine_imm(qy, 0), b.fsub(v, dy), b.fadd(v, dy));
                                let t = self.cs_bilinear(0, f0, sx, sy, [w, h, pitch]);
                                b.store(vacc, b.fadd(b.load(vacc), t));
                            }
                        },
                    );
                    let acc = b.load(vacc);
                    out = if mode == 1 {
                        acc
                    } else {
                        b.fmul_imm(acc, 0.0625)
                    };
                }
            }
            // Modes 0 and 1 select a copy or a paired narrow blur. Modes 2 and 3
            // downsample odd or even grids. The even grid uses bilinear reads.
            OP_CS_BLUR => {
                let mode = self.extra() & 3;
                let div_a = (self.extra() & 4) != 0;
                let f0 = self.format(0);
                let pi = b.param(4, 16);
                let w = b.channel(pi, 0);
                let h = b.channel(pi, 1);
                let pitch = b.channel(pi, 2);
                let rc = b.param(4, OFFSET_COPY_RC);
                let cs_p = b.param(4, OFFSET_BLUR_EDR);
                let edr = b.channel(cs_p, 0);
                let outside = b.ine_imm(b.channel(cs_p, 1), 0);
                let cs_n = b.channel(cs_p, 2);
                let inv_n2 = b.channel(cs_p, 3);
                let cx = b.channel(uv0, 0);
                let cy = b.channel(uv0, 1);
                let px = b.f2i32(b.ffloor(b.channel(uv1, 0)));
                let py = b.f2i32(b.ffloor(b.channel(uv1, 1)));
                let rx0 = b.f2i32(b.channel(rc, 0));
                let ry0 = b.f2i32(b.channel(rc, 1));
                let rx1 = b.f2i32(b.channel(rc, 2));
                let ry1 = b.f2i32(b.channel(rc, 3));
                let inside = b.iand(
                    b.iand(b.ige(px, rx0), b.ilt(px, rx1)),
                    b.iand(b.ige(py, ry0), b.ilt(py, ry1)),
                );
                if mode == 0 {
                    out = b.if_else(
                        b.ior(inside, outside),
                        || self.cs_bilinear(0, f0, cx, cy, [w, h, pitch]),
                        || b.imm_vec4(0.0, 0.0, 0.0, 0.0),
                    );
                } else {
                    out = b.if_else(
                        inside,
                        || {
                            let in_col;
                            if mode == 1 {
                                let vk = b.variable(VariableKind::Index, 0, c"nb_k");
                                let vacc = b.variable(VariableKind::Sum, 0, c"nb_acc");
                                b.store(vk, b.imm_int(0));
                                b.store(vacc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                                b.index_loop(
                                    vk,
                                    |k| b.ige(k, cs_n),
                                    |k| {
                                        let pidx = b.ushr_imm(k, 1);
                                        let pos = b.ine_imm(b.iand_imm(k, 1), 0);
                                        let ov = b.indexed_param(
                                            2,
                                            b.iadd_imm(b.ishl_imm(pidx, 3), OFFSET_BLUR_OFF as i32),
                                        );
                                        let wk = b.indexed_param(
                                            1,
                                            b.iadd_imm(b.ishl_imm(pidx, 2), OFFSET_BLUR_W as i32),
                                        );
                                        let ox = b.channel(ov, 0);
                                        let oy = b.channel(ov, 1);
                                        let sx = b.bcsel(pos, b.fadd(cx, ox), b.fsub(cx, ox));
                                        let sy = b.bcsel(pos, b.fadd(cy, oy), b.fsub(cy, oy));
                                        let t = self.cs_bilinear(0, f0, sx, sy, [w, h, pitch]);
                                        b.store(vacc, b.fadd(b.load(vacc), b.fmul(t, wk)));
                                    },
                                );
                                let mut acc = b.load(vacc);
                                if div_a {
                                    let inv =
                                        b.fdiv(one, b.fmax(b.channel(acc, 3), b.imm_float(0.001)));
                                    acc = b.fmul(acc, inv);
                                }
                                in_col = self.with_alpha(
                                    b.fmul(b.channels(acc, 0x7), edr),
                                    b.channel(acc, 3),
                                );
                            } else {
                                if mode == 2 {
                                    let hoff =
                                        b.fsub(b.imm_float(0.5), b.fmul_imm(b.i2f32(cs_n), 0.5));
                                    let x0 = b.f2i32(b.ffloor(b.fadd(cx, hoff)));
                                    let y0 = b.f2i32(b.ffloor(b.fadd(cy, hoff)));
                                    let vj = b.variable(VariableKind::Index, 0, c"do_j");
                                    let vi = b.variable(VariableKind::Index, 0, c"do_i");
                                    let vacc = b.variable(VariableKind::Sum, 0, c"do_acc");
                                    b.store(vj, b.imm_int(0));
                                    b.store(vacc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                                    b.index_loop(
                                        vj,
                                        |j| b.ige(j, cs_n),
                                        |j| {
                                            b.store(vi, b.imm_int(0));
                                            b.index_loop(
                                                vi,
                                                |i| b.ige(i, cs_n),
                                                |i| {
                                                    let t = self.fetch_zero(
                                                        0,
                                                        f0,
                                                        b.iadd(x0, i),
                                                        b.iadd(y0, j),
                                                        [w, h, pitch],
                                                    );
                                                    b.store(vacc, b.fadd(b.load(vacc), t));
                                                },
                                            );
                                        },
                                    );
                                    in_col = b.fmul(b.load(vacc), inv_n2);
                                } else {
                                    let hoff = b.fsub(b.imm_float(0.5), b.i2f32(cs_n));
                                    let x0 = b.ffloor(b.fadd(cx, hoff));
                                    let y0 = b.ffloor(b.fadd(cy, hoff));
                                    let vj = b.variable(VariableKind::Index, 0, c"de_j");
                                    let vi = b.variable(VariableKind::Index, 0, c"de_i");
                                    let vacc = b.variable(VariableKind::Sum, 0, c"de_acc");
                                    b.store(vj, b.imm_int(0));
                                    b.store(vacc, b.imm_vec4(0.0, 0.0, 0.0, 0.0));
                                    b.index_loop(
                                        vj,
                                        |j| b.ige(j, cs_n),
                                        |j| {
                                            let sy = b
                                                .fadd(y0, b.i2f32(b.iadd_imm(b.ishl_imm(j, 1), 1)));
                                            b.store(vi, b.imm_int(0));
                                            b.index_loop(
                                                vi,
                                                |i| b.ige(i, cs_n),
                                                |i| {
                                                    let sx = b.fadd(
                                                        x0,
                                                        b.i2f32(b.iadd_imm(b.ishl_imm(i, 1), 1)),
                                                    );
                                                    let t = self.cs_bilinear(
                                                        0,
                                                        f0,
                                                        sx,
                                                        sy,
                                                        [w, h, pitch],
                                                    );
                                                    b.store(vacc, b.fadd(b.load(vacc), t));
                                                },
                                            );
                                        },
                                    );
                                    in_col = b.fmul(b.load(vacc), inv_n2);
                                }
                            }
                            in_col
                        },
                        || {
                            b.if_else(
                                outside,
                                || self.cs_bilinear(0, f0, cx, cy, [w, h, pitch]),
                                || b.imm_vec4(0.0, 0.0, 0.0, 0.0),
                            )
                        },
                    );
                }
            }
            _ => {
                out = self.fragment_stages(col, uv0, uv1, one, ma, dst);
            }
        }

        if self.op() == OP_COPY_CLAMP && self.program_id(0) != 0 {
            let mut c = b.channels(out, 0x7);
            let prog = self.programs[(self.program_id(0) - 1) as usize];
            for k in 0..CPROG_OPS {
                c = self.color_opcode((prog >> (5 * k)) & 31, c, PARAM_STRIDE + ((k * 7) * 16));
            }
            out = self.with_alpha(c, one);
        }
        if self.blend() != SB_HW || xr {
            out = self.shader_blend(
                self.blend(),
                if raw_out || (self.blend() == SB_VCM) {
                    out
                } else {
                    b.fsat(out)
                },
                dst.expect("shader destination"),
                raw_out,
            );
        }
        if xr {
            let wm = b.param(1, OFFSET_BLEND + 24);
            let mut ch = [out; 3];
            for i in 0..3 {
                let keep = b.ieq_imm(b.iand_imm(wm, 8 >> i), 0);
                ch[i as usize] = b.iadd_imm(
                    b.ishl_imm(
                        self.to_u8(b.bcsel(
                            keep,
                            b.channel(dst.expect("XR destination"), i),
                            b.channel(out, i),
                        )),
                        1,
                    ),
                    384,
                );
            }
            let pk = b.bit_or(
                b.bit_or(b.ishl_imm(ch[0], 20), b.ishl_imm(ch[1], 10)),
                ch[2],
            );
            if xr2p {
                let keep_a = b.ieq_imm(b.iand_imm(wm, 1), 0);
                let a8 = self.to_u8(b.bcsel(
                    keep_a,
                    b.channel(dst.expect("XR destination"), 3),
                    b.channel(out, 3),
                ));
                let zpk = b.imm_int(((384 << 20) | (384 << 10)) | 384);
                b.store(o, b.bcsel(b.ieq_imm(a8, 0), zpk, pk));
                b.store(o1.expect("two-plane alpha output"), a8);
            } else {
                if xr1p {
                    let keep_a = b.ieq_imm(b.iand_imm(wm, 1), 0);
                    let a8 = self.to_u8(b.bcsel(
                        keep_a,
                        b.channel(dst.expect("XR destination"), 3),
                        b.channel(out, 3),
                    ));
                    b.store(o, b.bcsel(b.ieq_imm(a8, 0), b.imm_int(0), pk));
                } else {
                    b.store(o, pk);
                }
            }
        } else {
            b.store(o, if f16 && !raw_out { b.fsat(out) } else { out });
        }
    }
}
