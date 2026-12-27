//! Weighted taps and variable blur over a summed-area table.
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment, stage};
use crate::color_nir::{Pred, Variable, VariableKind};
use core::ffi::CStr;

impl<'a> Builder<'a> {
    // One NIR loop serves every runtime tap count. Keep the accumulator load
    // in the caller so the sample, weight and rounding order stay explicit.
    pub(super) fn sum_taps(
        self,
        index_name: &'static CStr,
        sum_name: &'static CStr,
        done: impl FnOnce(Def<'a>) -> Pred<'a>,
        add: impl FnOnce(Def<'a>, Variable<'a>) -> Def<'a>,
    ) -> Variable<'a> {
        let b = self;
        let index = b.variable(VariableKind::Index, 0, index_name);
        let sum = b.variable(VariableKind::Sum, 0, sum_name);
        b.store(index, b.imm_int(0));
        b.store(sum, b.transparent());
        b.index_loop(index, done, |k| b.store(sum, add(k, sum)));
        sum
    }

    pub(super) fn tap_offset(self, k: Def<'a>) -> Def<'a> {
        self.indexed_param(
            2,
            self.iadd_imm(self.ishl_imm(k, 3), self.offsets().blur_off as i32),
        )
    }

    pub(super) fn tap_weight(self, k: Def<'a>) -> Def<'a> {
        self.indexed_param(
            1,
            self.iadd_imm(self.ishl_imm(k, 2), self.offsets().blur_w as i32),
        )
    }
}

impl<'a> Fragment<'a> {
    fn inverse_alpha(&self, color: Def<'a>) -> Def<'a> {
        let b = self.builder;
        b.fdiv(self.one, b.fmax(b.channel(color, 3), b.imm_float(0.001)))
    }

    pub(super) fn finish_blur(
        &self,
        mut sum: Def<'a>,
        divide: bool,
        edr: Option<Def<'a>>,
    ) -> Def<'a> {
        let b = self.builder;
        if divide {
            sum = b.fmul(sum, self.inverse_alpha(sum));
        }
        let edr = edr.unwrap_or_else(|| b.param(1, b.offsets().blur_edr));
        b.with_alpha(b.fmul(b.channels(sum, 7), edr), b.channel(sum, 3))
    }

    pub(super) fn blur(&self) -> Def<'a> {
        let b = self.builder;
        let uv = self.uv[0];
        let count = b.param(1, b.offsets().cs_n);
        let sample = |at| {
            if self.key & (1 << 46) != 0 {
                b.blur_sample(at)
            } else {
                self.sample_at(0, at)
            }
        };
        let sum = b.sum_taps(
            c"bl_k",
            c"bl_acc",
            |k| b.ige(k, count),
            |k, sum| {
                let off = b.tap_offset(k);
                let weight = b.tap_weight(k);
                let mut color = sample(b.fadd(uv, off));
                // Symmetry 1 uses the opposite offset. Symmetry 2 includes all
                // four sign combinations with the same weight.
                match (self.extra() >> 1) & 3 {
                    1 => color = b.fadd(color, sample(b.fsub(uv, off))),
                    2 => {
                        let x = b.channel(off, 0);
                        let y = b.channel(off, 1);
                        color = b.fadd(color, sample(b.fadd(uv, b.vec2(x, b.fneg(y)))));
                        color = b.fadd(color, sample(b.fadd(uv, b.vec2(b.fneg(x), y))));
                        color = b.fadd(color, sample(b.fsub(uv, off)));
                    }
                    _ => {}
                }
                b.fadd(b.load(sum), b.fmul(color, weight))
            },
        );
        self.finish_blur(b.load(sum), self.extra() & 1 != 0, None)
    }

    pub(super) fn variable_blur(&self) -> Def<'a> {
        let b = self.builder;
        let fill = self.extra() & 4 != 0;
        let [u0, u1, u2] = [0, 16, 32].map(|offset| b.param(4, b.offsets().vb + offset));
        let edr = b.param(1, b.offsets().vb_edr);
        let (mx, my) = if self.kind(1) == stage::TEX {
            let mask = self.sample(1);
            (
                b.channel(mask, if fill { 0 } else { 3 }),
                b.channel(mask, if fill { 1 } else { 3 }),
            )
        } else {
            (self.one, self.one)
        };
        let radius = b.fmul(b.channel(u0, 0), b.fsat(mx));
        let weight = b.fsat(my);
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        let mut color = b.vblur_box(u, v, radius);
        match self.extra() & 3 {
            2 => {
                let shifted = b.vblur_box(u, b.fadd(v, b.channel(u0, 3)), radius);
                color = b.fmul(color, self.inverse_alpha(shifted));
            }
            1 => {
                let scale = self.inverse_alpha(color);
                color = b.with_alpha(b.fmul(b.channels(color, 7), scale), self.one);
            }
            _ => {}
        }
        if fill {
            let larger = b.vblur_box(u, v, b.channel(u2, 0));
            color = self.fill_blur(color, larger, weight, u2);
        }
        let fade = b.fsat(b.fadd(b.fmul(b.channel(u1, 2), radius), b.channel(u1, 3)));
        b.with_alpha(
            b.fmul(b.channels(color, 7), b.fmul(fade, edr)),
            b.fmul(b.channel(color, 3), fade),
        )
    }

    fn fill_blur(
        &self,
        color: Def<'a>,
        fill: Def<'a>,
        weight: Def<'a>,
        params: Def<'a>,
    ) -> Def<'a> {
        let b = self.builder;
        let a = b.channel(color, 3);
        let inv = b.fdiv(self.one, b.fmax(a, b.imm_float(1e-4)));
        let dark = b.fmul(b.channel(params, 1), weight);
        let light = b.fmul(b.channel(params, 2), weight);
        let normal = b.fsat(b.fmul(b.channel(params, 3), weight));
        let rgb = b.fmul(b.channels(color, 7), inv);
        // The larger window's padding contributes zero coverage. Recover
        // its straight color independently of the smaller window.
        let fill_alpha = b.fmax(b.channel(fill, 3), b.imm_float(1e-4));
        let fill_rgb = b.fdiv(b.channels(fill, 7), fill_alpha);
        let lo = b.fmin(rgb, fill_rgb);
        let hi = b.fmax(rgb, fill_rgb);
        let base = b.fsub(self.one, b.fadd(dark, light));
        let mix = b.fadd(
            b.fadd(b.fmul(lo, dark), b.fmul(hi, light)),
            b.fmul(rgb, base),
        );
        b.with_alpha(b.fmul(b.flrp(mix, fill_rgb, normal), a), a)
    }
}
