//! Color programs, texture functions and shader blends from mfws.c at 2da7fdf.
use super::{Def, Reference, values::*};

impl<'a> Reference<'a> {
    fn max3(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.fmax(b.fmax(b.channel(v, 0), b.channel(v, 1)), b.channel(v, 2))
    }

    // Keep log2 away from zero. The floor is exactly 2^-64.
    fn cp_pow(&self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.fpow(b.fmax(x, b.imm_float(f32::from_bits(0x1f80_0000))), y)
    }

    fn cp_pow_imm(&self, x: Def<'a>, y: f32) -> Def<'a> {
        let b = self.b;
        self.cp_pow(x, b.imm_float(y))
    }

    fn cp_sign(&self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.bcsel(b.flt_imm(x, 0.0), b.fneg(y), y)
    }

    // Each opcode has seven float4 parameters. The transfer curves operate
    // on magnitudes and restore the input sign after conversion.
    pub(super) fn color_opcode(&self, op: u32, c: Def<'a>, off: u32) -> Def<'a> {
        let b = self.b;
        let x = b.fabs(c);
        let zero = b.imm_float(0.0);
        match op {
            1 => b.fadd(
                b.fadd(
                    b.fmul(b.param(3, off), b.channel(c, 0)),
                    b.fmul(b.param(3, off + 16), b.channel(c, 1)),
                ),
                b.fadd(
                    b.fmul(b.param(3, off + 32), b.channel(c, 2)),
                    b.param(3, off + 48),
                ),
            ),
            2 => self.cp_sign(c, self.cp_pow(x, b.param(3, off))),
            3 | 4 => {
                let a = b.param(3, off + 16);
                let d = b.param(3, off + 32);
                let v = self.cp_pow(b.fadd(b.fmul(a, x), d), b.param(3, off));
                let low = b.flt(x, b.fneg(b.fdiv(d, a)));
                if op == 3 {
                    return self.cp_sign(c, b.bcsel(low, zero, v));
                }
                let e = b.param(3, off + 48);
                self.cp_sign(c, b.bcsel(low, e, b.fadd(v, e)))
            }
            5 => {
                let v = self.cp_pow(
                    b.fadd(b.fmul(b.param(3, off + 16), x), b.param(3, off + 32)),
                    b.param(3, off),
                );
                self.cp_sign(
                    c,
                    b.bcsel(
                        b.flt(x, b.param(3, off + 64)),
                        b.fmul(b.param(3, off + 48), x),
                        v,
                    ),
                )
            }
            6 => {
                let v = self.cp_pow(
                    b.fadd(b.fmul(b.param(3, off + 16), x), b.param(3, off + 32)),
                    b.param(3, off),
                );
                self.cp_sign(
                    c,
                    b.bcsel(
                        b.flt(x, b.param(3, off + 64)),
                        b.fadd(b.fmul(b.param(3, off + 48), x), b.param(3, off + 96)),
                        b.fadd(v, b.param(3, off + 80)),
                    ),
                )
            }
            // HLG signal to scene-linear RGB, scaled by the first parameter.
            13 => {
                let mut hi = b.fexp2(b.fmul_imm(
                    b.fadd_imm(x, -0.5599107146263123),
                    5.591816425323486 * core::f64::consts::LOG2_E,
                ));
                hi = b.fmul_imm(b.fadd_imm(hi, 0.2846689224243164), 1.0 / 12.0);
                let lo = b.fmul_imm(b.fmul(x, x), 1.0 / 3.0);
                let v = b.bcsel(b.fgt_imm(x, 0.5), hi, lo);
                b.fmul(self.cp_sign(c, v), b.param(1, off))
            }
            14 => {
                let v = b.fmul(x, b.param(1, off));
                let lo = b.fsqrt(b.fmul_imm(v, 3.0));
                let mut hi = b.flog2(b.fmax(
                    b.fadd_imm(b.fmul_imm(v, 12.0), -0.2846689224243164),
                    b.imm_float(f32::from_bits(0x1f80_0000)),
                ));
                hi = b.fadd_imm(
                    b.fmul_imm(hi, 0.1788327693939209 * core::f64::consts::LN_2),
                    0.5599107146263123,
                );
                self.cp_sign(c, b.bcsel(b.fgt_imm(v, 1.0 / 12.0), hi, lo))
            }
            // PQ signal to linear RGB. One represents 10,000 nits.
            15 => {
                let e = self.cp_pow_imm(x, f32::from_bits(0x3c4f_cdac));
                let q = b.fdiv(
                    b.fadd_imm(e, -0.8359375),
                    b.fadd_imm(b.fmul_imm(e, -18.6875), 18.8515625),
                );
                let mut v = b.bcsel(
                    b.fgt_imm(q, 0.0),
                    self.cp_pow_imm(q, f32::from_bits(0x40c8_e057)),
                    zero,
                );
                v = b.bcsel(b.fge_imm(x, 1.0), b.imm_float(1.0), v);
                b.fmul(self.cp_sign(c, v), b.param(1, off))
            }
            16 => {
                let e = self.cp_pow_imm(b.fmul(x, b.param(1, off)), 0.159302);
                let q = b.fdiv(
                    b.fadd_imm(b.fmul_imm(e, 18.8515625), 0.8359375),
                    b.fadd_imm(b.fmul_imm(e, 18.6875), 1.0),
                );
                self.cp_sign(c, self.cp_pow_imm(q, 78.84375))
            }
            17 => {
                let p0 = b.param(4, off);
                let p1 = b.param(4, off + 16);
                let l = b.fadd(
                    b.fdot3(c, b.channels(p1, 0x7)),
                    b.fmul(b.channel(p1, 3), self.max3(c)),
                );
                let f = self.cp_pow(b.fmax(b.fabs(l), b.imm_float(0.0001)), b.channel(p0, 1));
                b.fmul(c, b.fmul(f, b.channel(p0, 0)))
            }
            20 => {
                let p0 = b.param(4, off);
                let p1 = b.param(4, off + 16);
                let p2 = b.param(4, off + 32);
                let p3 = b.param(4, off + 48);
                let v = b.fmul(c, b.channel(p0, 0));
                let m = b.fmax(self.max3(v), b.imm_float(0.001));
                let mut u = b.fadd(b.fmul(m, b.channel(p0, 3)), b.channel(p1, 0));
                u = b.fmul(
                    b.fadd(b.fsqrt(b.fmax(u, zero)), b.channel(p1, 1)),
                    b.channel(p1, 2),
                );
                let w = b.fsub(b.imm_float(1.0), u);
                let mut mid = b.fadd(
                    b.fmul(w, b.channel(p2, 1)),
                    b.fmul(b.fmul_imm(b.channel(p2, 2), 2.0), u),
                );
                mid = b.fadd(b.fmul(mid, w), b.fmul(b.fmul(u, u), b.channel(p2, 3)));
                let top = b.fadd(b.fmul(m, b.channel(p3, 2)), b.channel(p3, 1));
                let mut t = b.bcsel(b.flt(b.channel(p0, 1), m), top, mid);
                t = b.bcsel(b.flt(m, b.channel(p2, 0)), b.fmul(m, b.channel(p3, 0)), t);
                t = self.cp_pow(b.fmul(t, b.channel(p1, 3)), b.channel(p3, 3));
                let lim = b.channel(p0, 2);
                b.fmin(b.fmul(v, b.fdiv(b.fmul(t, lim), m)), lim)
            }
            CP_TONE => {
                let p = b.param(4, off);
                b.fsat(b.fadd(b.fmul(c, b.channel(p, 0)), b.channel(p, 1)))
            }
            _ => c,
        }
    }

    // The program runs on straight RGB. Y′CbCr and opaque inputs skip the divide.
    pub(super) fn color_program(&self, s: u32, t: Def<'a>) -> Def<'a> {
        let b = self.b;
        let id = self.program_id(s);
        if id == 0 {
            return t;
        }
        let prog = self.programs[(id - 1) as usize];
        let block = if s != 0 && self.program_id(0) != 0 {
            2 * PARAM_STRIDE
        } else {
            PARAM_STRIDE
        };
        let mut c = b.channels(t, 0x7);
        let a = b.channel(t, 3);
        let premultiplied = !matches!(
            self.format(s),
            FMT_YCC422 | FMT_YCC422_YF | FMT_YCC_2P | FMT_X420
        ) && self.input(s) != IN_XRG;
        if premultiplied {
            c = b.fmul(c, b.frcp(b.fmax(a, b.imm_float(0.0001))));
        }
        for k in 0..CPROG_OPS {
            c = self.color_opcode((prog >> (5 * k)) & 31, c, block + ((k * 7) * 16));
        }
        if self.clamp(s) {
            c = b.fsat(c);
        }
        if premultiplied {
            c = b.fmul(c, a);
        }
        self.with_alpha(c, a)
    }

    // Five float4 columns carry RGBA and the bias, followed by P0 and P1.
    // The unclamped blend path allows alpha above one to extrapolate.
    pub(super) fn vcm(&self, off: u32, s: Def<'a>, k2: Def<'a>, clamp_rgb: bool) -> Def<'a> {
        let b = self.b;
        let a = b.channel(s, 3);
        let ia = b.frcp(b.fmax(a, b.imm_float(1e-06)));
        let mut o = b.param(4, off + 64);
        for i in 0..4 {
            let x = if i == 3 {
                a
            } else {
                b.fmul(b.channel(s, i), ia)
            };
            o = b.fadd(o, b.fmul(b.param(4, off + (i * 16)), x));
        }
        let fa = b.fmul(b.fsat(b.channel(o, 3)), k2);
        let mut rgb = b.fmul(b.channels(o, 0x7), fa);
        let p = b.param(2, off + 80);
        let p0 = b.channel(p, 0);
        let p1 = b.channel(p, 1);
        let mut u = b.fdiv(rgb, b.fmax(fa, b.imm_float(1e-06)));
        let m = self.max3(u);
        let scaled = b.bcsel(b.flt(p0, m), b.fmul(u, b.fdiv(p0, m)), u);
        let clamped = b.fmin(b.fmax(u, b.imm_float(-0.75)), p0);
        u = b.bcsel(b.fgt_imm(p1, 0.0), scaled, clamped);
        rgb = b.bcsel(b.fgt_imm(p0, 0.0), b.fmul(u, fa), rgb);
        if clamp_rgb {
            rgb = b.fmin(b.fmax(rgb, b.imm_float(0.0)), b.fmin(fa, b.imm_float(1.0)));
            return self.with_alpha(rgb, b.fsat(fa));
        }
        self.with_alpha(rgb, fa)
    }

    pub(super) fn texfn(&self, tf: u32, c: Def<'a>, t: Def<'a>, other: Option<Def<'a>>) -> Def<'a> {
        let b = self.b;
        let k0 = b.param(4, OFFSET_TF);
        let a = b.channel(c, 3);
        match tf {
            TF_LUMC => {
                let ia = b.frcp(b.fmax(a, b.imm_float(0.0001)));
                let u = b.fmul(b.channels(c, 0x7), ia);
                let l = b.fsat(b.fdot3(u, b.imm_vec3(0.2126, 0.7152, 0.0722)));
                let mut y = b.fadd(b.fmul(b.channel(k0, 0), l), b.channel(k0, 1));
                y = b.fadd(b.fmul(y, l), b.channel(k0, 2));
                y = b.fsat(b.fadd(b.fmul(y, l), b.channel(k0, 3)));
                let o = b.fmul(b.flrp(u, b.vec3(y, y, y), t), a);
                self.with_alpha(o, a)
            }
            // Round every premultiplied column contribution and every sum.
            TF_CM4 => {
                let mut sum = c;
                for i in 0..4 {
                    let column = b.param(4, OFFSET_HK + (i * 16));
                    let term = self.round_rgba(b.fmul(column, b.channel(c, i)));
                    sum = if i != 0 {
                        self.round_rgba(b.fadd(sum, term))
                    } else {
                        term
                    };
                }
                let bias = b.param(4, OFFSET_HK + 64);
                sum = self.round_rgba(b.fadd(sum, bias));
                self.with_alpha(b.channels(sum, 7), b.fsat(b.channel(sum, 3)))
            }
            TF_CM3 => {
                let k1 = b.param(4, OFFSET_TF + 16);
                let k2 = b.param(4, OFFSET_TF + 32);
                let cr = b.vec3(b.channel(k0, 0), b.channel(k0, 1), b.channel(k0, 2));
                let cg = b.vec3(b.channel(k0, 3), b.channel(k1, 0), b.channel(k1, 1));
                let cb = b.vec3(b.channel(k1, 2), b.channel(k1, 3), b.channel(k2, 0));
                let ca = b.vec3(b.channel(k2, 1), b.channel(k2, 2), b.channel(k2, 3));
                let mut o = b.fmul(cr, b.channel(c, 0));
                o = b.fadd(o, b.fmul(cg, b.channel(c, 1)));
                o = b.fadd(o, b.fmul(cb, b.channel(c, 2)));
                o = b.fadd(o, b.fmul(ca, a));
                self.with_alpha(b.fmul(o, t), b.fmul(a, t))
            }
            TF_SDRN => {
                let p = b.channel(k0, 0);
                let q = b.channel(k0, 1);
                let rgb = b.channels(c, 0x7);
                let m1 = b.fmax(self.max3(rgb), a);
                let o1 = b.fmul(rgb, b.fdiv(a, b.fmax(m1, b.imm_float(0.0001))));
                let u = b.fmul(rgb, b.frcp(b.fmax(a, b.imm_float(0.0001))));
                let m = self.max3(u);
                let sc = b.bcsel(
                    b.iand(b.flt(p, m), b.fgt_imm(m, 0.0)),
                    b.fdiv(p, m),
                    b.imm_float(1.0),
                );
                let o2 = b.fmul(b.fmul(u, sc), a);
                let o = b.bcsel(b.feq_imm(p, 1.0), o1, o2);
                self.with_alpha(b.bcsel(b.fgt_imm(q, 0.0), o, rgb), a)
            }
            TF_MIX => b.flrp(c, other.expect("MIX second color"), b.fsat(k0)),
            TF_GAIN => {
                let g = b.fmax(b.channel(k0, 0), b.imm_float(0.0));
                let rgb = b.fmin(b.fmul(b.channels(c, 0x7), g), a);
                self.with_alpha(rgb, a)
            }
            TF_CM3NB => {
                let k1 = b.param(4, OFFSET_TF + 16);
                let k2 = b.param(4, OFFSET_TF + 32);
                let cr = b.vec3(b.channel(k0, 0), b.channel(k0, 1), b.channel(k0, 2));
                let cg = b.vec3(b.channel(k0, 3), b.channel(k1, 0), b.channel(k1, 1));
                let cb = b.vec3(b.channel(k1, 2), b.channel(k1, 3), b.channel(k2, 0));
                let mut o = b.fmul(cr, b.channel(c, 0));
                o = b.fadd(o, b.fmul(cg, b.channel(c, 1)));
                o = b.fadd(o, b.fmul(cb, b.channel(c, 2)));
                self.with_alpha(o, a)
            }
            _ => c,
        }
    }

    fn blend_factor(
        &self,
        f: Def<'a>,
        sc: Def<'a>,
        dc: Def<'a>,
        sa: Def<'a>,
        da: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let one = b.imm_float(1.0);
        let v = [
            b.imm_float(0.0),
            one,
            sc,
            b.fsub(one, sc),
            sa,
            b.fsub(one, sa),
            dc,
            b.fsub(one, dc),
            da,
            b.fsub(one, da),
            b.fmin(sa, b.fsub(one, da)),
        ];
        let mut r = one;
        for i in (0..=10).rev() {
            r = b.bcsel(b.ieq_imm(f, i as u64), v[i as usize], r);
        }
        r
    }

    fn blend_op(&self, op: Def<'a>, s: Def<'a>, d: Def<'a>) -> Def<'a> {
        let b = self.b;
        let mut r = b.fadd(s, d);
        r = b.bcsel(b.ieq_imm(op, 1), b.fsub(s, d), r);
        r = b.bcsel(b.ieq_imm(op, 2), b.fsub(d, s), r);
        r = b.bcsel(b.ieq_imm(op, 3), b.fmin(s, d), r);
        r = b.bcsel(b.ieq_imm(op, 4), b.fmax(s, d), r);
        b.fsat(r)
    }

    fn round_half(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.channel(
            b.unpack_half_2x16(b.pack_half_2x16_split(v, b.imm_float(0.0))),
            0,
        )
    }

    pub(super) fn round_rgba(&self, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        let lo = b.unpack_half_2x16(b.pack_half_2x16(b.channels(v, 3)));
        let hi = b.unpack_half_2x16(b.pack_half_2x16(b.channels(v, 12)));
        b.vec4(
            b.channel(lo, 0),
            b.channel(lo, 1),
            b.channel(hi, 0),
            b.channel(hi, 1),
        )
    }

    pub(super) fn shader_blend(&self, sb: u32, s: Def<'a>, d: Def<'a>, raw_out: bool) -> Def<'a> {
        let b = self.b;
        let one = b.imm_float(1.0);
        let sa = b.channel(s, 3);
        let da = b.channel(d, 3);
        match sb {
            SB_SOVER => {
                let r = b.fadd(s, b.fmul(d, b.fsub(one, b.fsat(sa))));
                if raw_out { r } else { b.fsat(r) }
            }
            SB_STATE => {
                let st0 = b.param(4, OFFSET_BLEND);
                let st1 = b.param(2, OFFSET_BLEND + 16);
                let mut ch = [s; 4];
                for i in 0..4 {
                    let sc = b.channel(s, i);
                    let dc = b.channel(d, i);
                    let fs = self.blend_factor(
                        if i == 3 {
                            b.channel(st0, 3)
                        } else {
                            b.channel(st0, 0)
                        },
                        sc,
                        dc,
                        sa,
                        da,
                    );
                    let fd = self.blend_factor(
                        if i == 3 {
                            b.channel(st1, 0)
                        } else {
                            b.channel(st0, 1)
                        },
                        sc,
                        dc,
                        sa,
                        da,
                    );
                    ch[i as usize] = self.blend_op(
                        if i == 3 {
                            b.channel(st1, 1)
                        } else {
                            b.channel(st0, 2)
                        },
                        b.fmul(sc, fs),
                        b.fmul(dc, fd),
                    );
                }
                b.vec4(ch[0], ch[1], ch[2], ch[3])
            }
            SB_PLUSD => {
                let sad = b.fmul(d, sa);
                let t = b.fmax(b.fadd(b.fsub(s, self.splat(sa)), sad), b.imm_float(0.0));
                let o = b.fmin(b.fadd(b.fsub(d, sad), t), one);
                let oa = b.fsat(b.fsub(b.fadd(sa, da), b.fmul(sa, da)));
                b.bcsel(b.feq_imm(sa, 0.0), d, self.with_alpha(o, oa))
            }
            SB_VCM => {
                let ok = b.param(1, OFFSET_BVCM_OK);
                let v = self.vcm(OFFSET_BVCM, d, sa, false);
                let mut o = b.fadd(v, b.fmul(d, b.fsub(one, b.channel(v, 3))));
                o = if raw_out {
                    self.with_alpha(b.channels(o, 0x7), b.fsat(b.channel(o, 3)))
                } else {
                    b.fsat(o)
                };
                b.bcsel(b.ine_imm(ok, 0), o, d)
            }
            SB_CDG => {
                let inv_s = b.fsub(one, sa);
                let inv_d = b.fsub(one, da);
                let sa2 = b.fmul(sa, sa);
                let srgb = b.channels(s, 0x7);
                let drgb = b.channels(d, 0x7);
                let base = b.fadd(b.fmul(drgb, inv_s), b.fmul(srgb, inv_d));
                let den = b.fmax(b.fsub(b.vec3(sa, sa, sa), srgb), b.imm_float(0.0001));
                let bb = b.fmin(b.fdiv(b.fmul(drgb, sa2), den), sa);
                let oa = b.fadd(b.fadd(b.fmul(da, inv_s), b.fmul(sa, inv_d)), b.fmul(sa, da));
                b.fsat(self.with_alpha(b.fadd(base, bb), oa))
            }
            // The brightest destination channel sets the shared RGB headroom.
            SB_ADC => {
                let sum = self.round_rgba(b.fadd(self.round_rgba(s), d));
                if !raw_out {
                    return b.fsat(sum);
                }
                let peak = b.fmax(b.channel(d, 0), b.fmax(b.channel(d, 1), b.channel(d, 2)));
                let limit = b.fmax(
                    b.imm_float(1.1591797),
                    self.round_half(b.fadd_imm(peak, 0.1590576171875)),
                );
                self.with_alpha(b.fmin(b.channels(sum, 7), limit), b.fsat(b.channel(sum, 3)))
            }
            SB_DRK => {
                let srgb = b.channels(s, 0x7);
                let drgb = b.channels(d, 0x7);
                let m = b.fmin(
                    b.fmul(srgb, b.vec3(da, da, da)),
                    b.fmul(drgb, b.vec3(sa, sa, sa)),
                );
                let rgb = b.fadd(
                    m,
                    b.fadd(b.fmul(srgb, b.fsub(one, da)), b.fmul(drgb, b.fsub(one, sa))),
                );
                let oa = b.fsat(b.fsub(b.fadd(sa, da), b.fmul(sa, da)));
                self.with_alpha(if raw_out { rgb } else { b.fsat(rgb) }, oa)
            }
            SB_SDFU => {
                let k = b.param(1, OFFSET_SDF_K);
                let empty = b.feq_imm(da, 0.0);
                let d0 = b.bcsel(empty, b.imm_float(1e+04), b.channel(d, 0));
                let d1 = b.bcsel(empty, b.imm_float(0.0), b.channel(d, 1));
                let d2 = b.bcsel(empty, b.imm_float(0.0), b.channel(d, 2));
                let s0 = b.channel(s, 0);
                let s1 = b.channel(s, 1);
                let s2 = b.channel(s, 2);
                let dot = b.fadd(b.fmul(s1, d1), b.fmul(s2, d2));
                let kk = b.fmul(b.fsat(b.fsub(b.imm_float(0.5), b.fmul_imm(dot, 0.5))), k);
                let h_sm = b.fsat(b.fadd_imm(
                    b.fdiv(
                        b.fmul_imm(b.fsub(d0, s0), 0.5),
                        b.fmax(kk, b.imm_float(1e-09)),
                    ),
                    0.5,
                ));
                let h_hd = b.bcsel(b.flt(s0, d0), one, b.imm_float(0.0));
                let h = b.bcsel(b.fgt_imm(kk, 0.0), h_sm, h_hd);
                let o0 = b.fsub(b.flrp(d0, s0, h), b.fmul(kk, b.fmul(h, b.fsub(one, h))));
                b.vec4(o0, b.flrp(d1, s1, h), b.flrp(d2, s2, h), one)
            }
            _ => s,
        }
    }
}
