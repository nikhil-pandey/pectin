//! QuartzCore fragment color programs, texture functions and shader blending.
//! Keep the order and precision of the NIR emitted by mfws.c, including each
//! explicit half-precision round trip and the unclamped paths for HDR targets.
#![forbid(unsafe_code)]

use crate::color_nir::{Builder, Def};
use core::f64::consts::{LN_2, LOG2_E};

pub(crate) mod display;

const LOG_FLOOR: f32 = f32::from_bits(0x1f80_0000); // 2^-64

const PROGRAM_OPS: u32 = 6;
const TONE: u32 = 31; // MFWS_CP_TONE in mfws.h, applied before linearization.

// The compositor has no texture-backed curve or cube instructions.
pub(crate) fn program_supported(program: u32) -> bool {
    (0..PROGRAM_OPS).all(|i| matches!((program >> (5 * i)) & 31, 0..=6 | 13..=17 | 20 | TONE))
}

// Reject a wide opcode before it can spill into the following instruction.
pub(crate) fn pack_program(steps: &[u8; PROGRAM_OPS as usize]) -> Option<u32> {
    let mut program = 0;
    for (index, &step) in steps.iter().enumerate() {
        if step > 31 {
            return None;
        }
        program |= u32::from(step) << (5 * index);
    }
    program_supported(program).then_some(program)
}

impl<'a> Builder<'a> {
    fn max3(self, rgb: Def<'a>) -> Def<'a> {
        let b = self;
        b.fmax(
            b.fmax(b.channel(rgb, 0), b.channel(rgb, 1)),
            b.channel(rgb, 2),
        )
    }

    pub(crate) fn with_alpha(self, rgb: Def<'a>, alpha: Def<'a>) -> Def<'a> {
        self.vec4(
            self.channel(rgb, 0),
            self.channel(rgb, 1),
            self.channel(rgb, 2),
            alpha,
        )
    }

    fn power(self, base: Def<'a>, exponent: Def<'a>) -> Def<'a> {
        // Preserve the shader's lower bound so Mesa can lower fpow through log2.
        self.fpow(self.fmax(base, self.imm_float(LOG_FLOOR)), exponent)
    }

    fn signed(self, original: Def<'a>, magnitude: Def<'a>) -> Def<'a> {
        self.bcsel(self.flt_imm(original, 0.0), self.fneg(magnitude), magnitude)
    }

    // Each opcode has seven float4 parameters. The curves operate on absolute
    // values and restore the sign, so negative components survive conversion.
    fn opcode(self, op: u32, c: Def<'a>, offset: u32) -> Def<'a> {
        let b = self;
        let p3 = |i: u32| b.param(3, offset + i * 16);
        let p4 = |i: u32| b.param(4, offset + i * 16);
        let x = b.fabs(c);
        let zero = b.imm_float(0.0);
        match op {
            1 => {
                // Column-major 3x3 matrix and bias.
                let r = b.fmul(p3(0), b.channel(c, 0));
                let g = b.fmul(p3(1), b.channel(c, 1));
                let rg = b.fadd(r, g);
                let blue = b.fmul(p3(2), b.channel(c, 2));
                b.fadd(rg, b.fadd(blue, p3(3)))
            }
            2 => b.signed(c, b.power(x, p3(0))),
            3 | 4 => {
                let a = p3(1);
                let d = p3(2);
                let v = b.power(b.fadd(b.fmul(a, x), d), p3(0));
                let low = b.flt(x, b.fneg(b.fdiv(d, a)));
                let value = if op == 3 {
                    b.bcsel(low, zero, v)
                } else {
                    let e = p3(3);
                    b.bcsel(low, e, b.fadd(v, e))
                };
                b.signed(c, value)
            }
            5 | 6 => {
                let v = b.power(b.fadd(b.fmul(p3(1), x), p3(2)), p3(0));
                let low = b.flt(x, p3(4));
                let linear = b.fmul(p3(3), x);
                let value = if op == 5 {
                    b.bcsel(low, linear, v)
                } else {
                    b.bcsel(low, b.fadd(linear, p3(6)), b.fadd(v, p3(5)))
                };
                b.signed(c, value)
            }
            13 => {
                // HLG signal to scene linear, scaled by p0.x.
                let hi = b.fexp2(b.fmul_imm(
                    b.fadd_imm(x, -0.5599107146263123),
                    5.591816425323486 * LOG2_E,
                ));
                let hi = b.fmul_imm(b.fadd_imm(hi, 0.2846689224243164), 1.0 / 12.0);
                let lo = b.fmul_imm(b.fmul(x, x), 1.0 / 3.0);
                let value = b.bcsel(b.fgt_imm(x, 0.5), hi, lo);
                b.fmul(b.signed(c, value), b.param(1, offset))
            }
            14 => {
                // Scaled linear to HLG signal.
                let v = b.fmul(x, b.param(1, offset));
                let lo = b.fsqrt(b.fmul_imm(v, 3.0));
                let base = b.fadd_imm(b.fmul_imm(v, 12.0), -0.2846689224243164);
                let hi = b.flog2(b.fmax(base, b.imm_float(LOG_FLOOR)));
                let hi = b.fadd_imm(
                    b.fmul_imm(hi, 0.1788327693939209 * LN_2),
                    0.5599107146263123,
                );
                b.signed(c, b.bcsel(b.fgt_imm(v, 1.0 / 12.0), hi, lo))
            }
            15 => {
                // PQ signal to linear (1 = 10,000 nits), scaled by p0.x.
                let e = b.power(x, b.imm_float(f32::from_bits(0x3c4f_cdac)));
                let q = b.fdiv(
                    b.fadd_imm(e, -0.8359375),
                    b.fadd_imm(b.fmul_imm(e, -18.6875), 18.8515625),
                );
                let v = b.bcsel(
                    b.fgt_imm(q, 0.0),
                    b.power(q, b.imm_float(f32::from_bits(0x40c8_e057))),
                    zero,
                );
                let v = b.bcsel(b.fge_imm(x, 1.0), b.imm_float(1.0), v);
                b.fmul(b.signed(c, v), b.param(1, offset))
            }
            16 => {
                // Scaled linear to PQ signal.
                let e = b.power(b.fmul(x, b.param(1, offset)), b.imm_float(0.159302));
                let q = b.fdiv(
                    b.fadd_imm(b.fmul_imm(e, 18.8515625), 0.8359375),
                    b.fadd_imm(b.fmul_imm(e, 18.6875), 1.0),
                );
                b.signed(c, b.power(q, b.imm_float(78.84375)))
            }
            17 => {
                // HLG system gamma. p1 weights the RGB components and their maximum.
                let p0 = p4(0);
                let p1 = p4(1);
                let l = b.fadd(
                    b.fdot3(c, b.channels(p1, 7)),
                    b.fmul(b.channel(p1, 3), b.max3(c)),
                );
                let f = b.power(b.fmax(b.fabs(l), b.imm_float(1e-4)), b.channel(p0, 1));
                b.fmul(c, b.fmul(f, b.channel(p0, 0)))
            }
            20 => {
                // A quadratic Bezier segment between two straight lines, then a power.
                let p0 = p4(0);
                let p1 = p4(1);
                let p2 = p4(2);
                let p3 = p4(3);
                let v = b.fmul(c, b.channel(p0, 0));
                let m = b.fmax(b.max3(v), b.imm_float(1e-3));
                let u = b.fadd(b.fmul(m, b.channel(p0, 3)), b.channel(p1, 0));
                let u = b.fmul(
                    b.fadd(b.fsqrt(b.fmax(u, zero)), b.channel(p1, 1)),
                    b.channel(p1, 2),
                );
                let w = b.fsub(b.imm_float(1.0), u);
                let mid = b.fadd(
                    b.fmul(w, b.channel(p2, 1)),
                    b.fmul(b.fmul_imm(b.channel(p2, 2), 2.0), u),
                );
                let mid = b.fadd(b.fmul(mid, w), b.fmul(b.fmul(u, u), b.channel(p2, 3)));
                let top = b.fadd(b.fmul(m, b.channel(p3, 2)), b.channel(p3, 1));
                let t = b.bcsel(b.flt(b.channel(p0, 1), m), top, mid);
                let t = b.bcsel(b.flt(m, b.channel(p2, 0)), b.fmul(m, b.channel(p3, 0)), t);
                let t = b.power(b.fmul(t, b.channel(p1, 3)), b.channel(p3, 3));
                let limit = b.channel(p0, 2);
                b.fmin(b.fmul(v, b.fdiv(b.fmul(t, limit), m)), limit)
            }
            TONE => {
                let p = p4(0);
                let scaled = b.fmul(c, b.channel(p, 0));
                b.fsat(b.fadd(scaled, b.channel(p, 1)))
            }
            _ => c,
        }
    }

    pub(crate) fn opcodes(self, mut rgb: Def<'a>, program: u32, block: u32) -> Def<'a> {
        for i in 0..PROGRAM_OPS {
            let op = (program >> (5 * i)) & 31;
            rgb = self.opcode(op, rgb, block + i * 7 * 16);
        }
        rgb
    }

    pub(crate) fn program(
        self,
        rgba: Def<'a>,
        program: u32,
        block: u32,
        premultiplied: bool,
        clamp: bool,
    ) -> Def<'a> {
        let b = self;
        let mut rgb = b.channels(rgba, 7);
        let alpha = b.channel(rgba, 3);
        if premultiplied {
            rgb = b.fmul(rgb, b.frcp(b.fmax(alpha, b.imm_float(1e-4))));
        }
        rgb = b.opcodes(rgb, program, block);
        if clamp {
            rgb = b.fsat(rgb);
        }
        if premultiplied {
            rgb = b.fmul(rgb, alpha);
        }
        b.with_alpha(rgb, alpha)
    }

    // QuartzCore vibrant_color_matrix. The UBO holds four columns, bias and (P0, P1).
    pub(crate) fn vcm(self, offset: u32, src: Def<'a>, scale: Def<'a>, clamp: bool) -> Def<'a> {
        let b = self;
        let a = b.channel(src, 3);
        let inverse = b.frcp(b.fmax(a, b.imm_float(1e-6)));
        let mut value = b.param(4, offset + 64);
        for i in 0..4 {
            let x = if i == 3 {
                a
            } else {
                b.fmul(b.channel(src, i), inverse)
            };
            value = b.fadd(value, b.fmul(b.param(4, offset + i * 16), x));
        }
        let alpha = b.fmul(b.fsat(b.channel(value, 3)), scale);
        let rgb = b.fmul(b.channels(value, 7), alpha);
        let p = b.param(2, offset + 80);
        let p0 = b.channel(p, 0);
        let p1 = b.channel(p, 1);
        let u = b.fdiv(rgb, b.fmax(alpha, b.imm_float(1e-6)));
        let m = b.max3(u);
        let scaled = b.bcsel(b.flt(p0, m), b.fmul(u, b.fdiv(p0, m)), u);
        let clamped = b.fmin(b.fmax(u, b.imm_float(-0.75)), p0);
        let u = b.bcsel(b.fgt_imm(p1, 0.0), scaled, clamped);
        let rgb = b.bcsel(b.fgt_imm(p0, 0.0), b.fmul(u, alpha), rgb);
        if clamp {
            let rgb = b.fmin(
                b.fmax(rgb, b.imm_float(0.0)),
                b.fmin(alpha, b.imm_float(1.0)),
            );
            b.with_alpha(rgb, b.fsat(alpha))
        } else {
            // The subsequent source-over can extrapolate past the matrix color when scale > 1.
            b.with_alpha(rgb, alpha)
        }
    }

    // MFWS_TF_* in mfws.h. The MIX function also consumes stage 1.
    pub(crate) fn texfn(self, tf: u32, c: Def<'a>, t: Def<'a>, other: Option<Def<'a>>) -> Def<'a> {
        const LUMC: u32 = 1;
        const CM3: u32 = 2;
        const SDRN: u32 = 3;
        const MIX: u32 = 4;
        const GAIN: u32 = 5;
        const CM3NB: u32 = 7;
        const CM4: u32 = 8;

        let b = self;
        let offsets = b.offsets();
        let k0 = b.param(4, offsets.tf);
        let a = b.channel(c, 3);
        match tf {
            LUMC => {
                let inverse = b.frcp(b.fmax(a, b.imm_float(1e-4)));
                let u = b.fmul(b.channels(c, 7), inverse);
                let l = b.fsat(b.fdot3(u, b.imm_vec3(0.2126, 0.7152, 0.0722)));
                let y = b.fadd(b.fmul(b.channel(k0, 0), l), b.channel(k0, 1));
                let y = b.fadd(b.fmul(y, l), b.channel(k0, 2));
                let y = b.fsat(b.fadd(b.fmul(y, l), b.channel(k0, 3)));
                let rgb = b.fmul(b.flrp(u, b.vec3(y, y, y), t), a);
                b.with_alpha(rgb, a)
            }
            CM4 => {
                // Premultiplied RGBA contributes to each output component. Round
                // every product and every partial sum before adding the next one.
                let term =
                    |i: u32| b.round_rgba(b.fmul(b.param(4, offsets.hk + i * 16), b.channel(c, i)));
                let mut sum = term(0);
                for i in 1..4 {
                    sum = b.round_rgba(b.fadd(sum, term(i)));
                }
                let bias = b.param(4, offsets.hk + 64);
                let sum = b.round_rgba(b.fadd(sum, bias));
                b.with_alpha(b.channels(sum, 7), b.fsat(b.channel(sum, 3)))
            }
            CM3 | CM3NB => {
                // Packed triplets spanning three float4 loads.
                let k1 = b.param(4, offsets.tf + 16);
                let k2 = b.param(4, offsets.tf + 32);
                let cr = b.vec3(b.channel(k0, 0), b.channel(k0, 1), b.channel(k0, 2));
                let cg = b.vec3(b.channel(k0, 3), b.channel(k1, 0), b.channel(k1, 1));
                let cb = b.vec3(b.channel(k1, 2), b.channel(k1, 3), b.channel(k2, 0));
                let ca = (tf == CM3)
                    .then(|| b.vec3(b.channel(k2, 1), b.channel(k2, 2), b.channel(k2, 3)));
                let rgb = b.fmul(cr, b.channel(c, 0));
                let rgb = b.fadd(rgb, b.fmul(cg, b.channel(c, 1)));
                let rgb = b.fadd(rgb, b.fmul(cb, b.channel(c, 2)));
                if let Some(ca) = ca {
                    let rgb = b.fadd(rgb, b.fmul(ca, a));
                    b.with_alpha(b.fmul(rgb, t), b.fmul(a, t))
                } else {
                    b.with_alpha(rgb, a)
                }
            }
            SDRN => {
                let p = b.channel(k0, 0);
                let q = b.channel(k0, 1);
                let rgb = b.channels(c, 7);
                let m1 = b.fmax(b.max3(rgb), a);
                let o1 = b.fmul(rgb, b.fdiv(a, b.fmax(m1, b.imm_float(1e-4))));
                let u = b.fmul(rgb, b.frcp(b.fmax(a, b.imm_float(1e-4))));
                let m = b.max3(u);
                let scale = b.bcsel(
                    b.iand(b.flt(p, m), b.fgt_imm(m, 0.0)),
                    b.fdiv(p, m),
                    b.imm_float(1.0),
                );
                let o2 = b.fmul(b.fmul(u, scale), a);
                let value = b.bcsel(b.feq_imm(p, 1.0), o1, o2);
                b.with_alpha(b.bcsel(b.fgt_imm(q, 0.0), value, rgb), a)
            }
            MIX => b.flrp(c, other.expect("MIX requires a second stage"), b.fsat(k0)),
            GAIN => {
                let gain = b.fmax(b.channel(k0, 0), b.imm_float(0.0));
                let rgb = b.fmin(b.fmul(b.channels(c, 7), gain), a);
                b.with_alpha(rgb, a)
            }
            _ => c,
        }
    }

    fn round_half(self, value: Def<'a>) -> Def<'a> {
        let packed = self.pack_half_2x16_split(value, self.imm_float(0.0));
        self.channel(self.unpack_half_2x16(packed), 0)
    }

    pub(crate) fn round_rgba(self, value: Def<'a>) -> Def<'a> {
        let b = self;
        let lo = b.unpack_half_2x16(b.pack_half_2x16(b.channels(value, 3)));
        let hi = b.unpack_half_2x16(b.pack_half_2x16(b.channels(value, 12)));
        b.vec4(
            b.channel(lo, 0),
            b.channel(lo, 1),
            b.channel(hi, 0),
            b.channel(hi, 1),
        )
    }

    // Metal's blend factor and operation are shader uniforms, so the choices
    // are emitted as comparisons and selects in NIR.
    fn blend_factor(
        self,
        factor: Def<'a>,
        sc: Def<'a>,
        dc: Def<'a>,
        sa: Def<'a>,
        da: Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let one = b.imm_float(1.0);
        let values = [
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
        let mut result = one;
        for (i, value) in values.into_iter().enumerate().rev() {
            result = b.bcsel(b.ieq_imm(factor, i as u64), value, result);
        }
        result
    }

    fn blend_op(self, op: Def<'a>, s: Def<'a>, d: Def<'a>) -> Def<'a> {
        let b = self;
        let value = b.fadd(s, d);
        let value = b.bcsel(b.ieq_imm(op, 1), b.fsub(s, d), value);
        let value = b.bcsel(b.ieq_imm(op, 2), b.fsub(d, s), value);
        let value = b.bcsel(b.ieq_imm(op, 3), b.fmin(s, d), value);
        let value = b.bcsel(b.ieq_imm(op, 4), b.fmax(s, d), value);
        b.fsat(value)
    }

    fn blend_state(self, src: Def<'a>, dst: Def<'a>, sa: Def<'a>, da: Def<'a>) -> Def<'a> {
        let b = self;
        let st0 = b.param(4, b.offsets().blend);
        let st1 = b.param(2, b.offsets().blend + 16);
        let channel = |i| {
            let sc = b.channel(src, i);
            let dc = b.channel(dst, i);
            let sf = b.channel(st0, if i == 3 { 3 } else { 0 });
            let fs = b.blend_factor(sf, sc, dc, sa, da);
            let df = if i == 3 {
                b.channel(st1, 0)
            } else {
                b.channel(st0, 1)
            };
            let fd = b.blend_factor(df, sc, dc, sa, da);
            let op = if i == 3 {
                b.channel(st1, 1)
            } else {
                b.channel(st0, 2)
            };
            b.blend_op(op, b.fmul(sc, fs), b.fmul(dc, fd))
        };
        b.vec4(channel(0), channel(1), channel(2), channel(3))
    }

    fn sdf_union(self, src: Def<'a>, dst: Def<'a>, da: Def<'a>, one: Def<'a>) -> Def<'a> {
        let b = self;
        let k = b.param(1, b.offsets().sdf_k);
        let empty = b.feq_imm(da, 0.0);
        let d0 = b.bcsel(empty, b.imm_float(10000.0), b.channel(dst, 0));
        let d1 = b.bcsel(empty, b.imm_float(0.0), b.channel(dst, 1));
        let d2 = b.bcsel(empty, b.imm_float(0.0), b.channel(dst, 2));
        let s0 = b.channel(src, 0);
        let s1 = b.channel(src, 1);
        let s2 = b.channel(src, 2);
        let dot = b.fadd(b.fmul(s1, d1), b.fmul(s2, d2));
        let width = b.fmul(b.fsat(b.fsub(b.imm_float(0.5), b.fmul_imm(dot, 0.5))), k);
        let delta = b.fdiv(
            b.fmul_imm(b.fsub(d0, s0), 0.5),
            b.fmax(width, b.imm_float(1e-9)),
        );
        let smooth = b.fsat(b.fadd_imm(delta, 0.5));
        let hard = b.bcsel(b.flt(s0, d0), one, b.imm_float(0.0));
        let h = b.bcsel(b.fgt_imm(width, 0.0), smooth, hard);
        let distance = b.fsub(b.flrp(d0, s0, h), b.fmul(width, b.fmul(h, b.fsub(one, h))));
        b.vec4(distance, b.flrp(d1, s1, h), b.flrp(d2, s2, h), one)
    }

    // SB_* from stage.h. The tile buffer supplies dst for these shader-side blends.
    pub(crate) fn blend(self, mode: u32, s: Def<'a>, d: Def<'a>, raw: bool) -> Def<'a> {
        const SOURCE_OVER: u32 = 2;
        const STATE: u32 = 3;
        const PLUS_DARKER: u32 = 4;
        const VCM: u32 = 5;
        const COLOR_DODGE: u32 = 6;
        const SDF_UNION: u32 = 7;
        const DARKEN: u32 = 8;
        const ADC: u32 = 9;
        let b = self;
        let one = b.imm_float(1.0);
        let sa = b.channel(s, 3);
        let da = b.channel(d, 3);
        match mode {
            SOURCE_OVER => {
                let result = b.fadd(s, b.fmul(d, b.fsub(one, b.fsat(sa))));
                if raw { result } else { b.fsat(result) }
            }
            STATE => b.blend_state(s, d, sa, da),
            PLUS_DARKER => {
                let sad = b.fmul(d, sa);
                let term = b.fadd(b.fsub(s, b.vec4(sa, sa, sa, sa)), sad);
                let t = b.fmax(term, b.imm_float(0.0));
                let value = b.fmin(b.fadd(b.fsub(d, sad), t), one);
                let alpha = b.fsat(b.fsub(b.fadd(sa, da), b.fmul(sa, da)));
                b.bcsel(b.feq_imm(sa, 0.0), d, b.with_alpha(value, alpha))
            }
            VCM => {
                let ok = b.param(1, b.offsets().bvcm_ok);
                let v = b.vcm(b.offsets().bvcm, d, sa, false);
                let value = b.fadd(v, b.fmul(d, b.fsub(one, b.channel(v, 3))));
                let value = if raw {
                    b.with_alpha(b.channels(value, 7), b.fsat(b.channel(value, 3)))
                } else {
                    b.fsat(value)
                };
                b.bcsel(b.ine_imm(ok, 0), value, d)
            }
            COLOR_DODGE => {
                let inv_s = b.fsub(one, sa);
                let inv_d = b.fsub(one, da);
                let sa2 = b.fmul(sa, sa);
                let srgb = b.channels(s, 7);
                let drgb = b.channels(d, 7);
                let base = b.fadd(b.fmul(drgb, inv_s), b.fmul(srgb, inv_d));
                let den = b.fmax(b.fsub(b.vec3(sa, sa, sa), srgb), b.imm_float(1e-4));
                let dodge = b.fmin(b.fdiv(b.fmul(drgb, sa2), den), sa);
                let alpha = b.fadd(b.fadd(b.fmul(da, inv_s), b.fmul(sa, inv_d)), b.fmul(sa, da));
                b.fsat(b.with_alpha(b.fadd(base, dodge), alpha))
            }
            ADC => {
                let sum = b.round_rgba(b.fadd(b.round_rgba(s), d));
                if !raw {
                    return b.fsat(sum);
                }
                // All three channels share the brightest destination component's headroom.
                let peak = b.fmax(b.channel(d, 0), b.fmax(b.channel(d, 1), b.channel(d, 2)));
                let limit = b.fmax(
                    b.imm_float(1.159_179_7),
                    b.round_half(b.fadd_imm(peak, 0.1590576171875)),
                );
                b.with_alpha(b.fmin(b.channels(sum, 7), limit), b.fsat(b.channel(sum, 3)))
            }
            DARKEN => {
                let srgb = b.channels(s, 7);
                let drgb = b.channels(d, 7);
                let m = b.fmin(
                    b.fmul(srgb, b.vec3(da, da, da)),
                    b.fmul(drgb, b.vec3(sa, sa, sa)),
                );
                let rgb = b.fadd(
                    m,
                    b.fadd(b.fmul(srgb, b.fsub(one, da)), b.fmul(drgb, b.fsub(one, sa))),
                );
                let alpha = b.fsat(b.fsub(b.fadd(sa, da), b.fmul(sa, da)));
                b.with_alpha(if raw { rgb } else { b.fsat(rgb) }, alpha)
            }
            SDF_UNION => b.sdf_union(s, d, da, one),
            _ => s,
        }
    }
}
