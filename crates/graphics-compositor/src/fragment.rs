//! WindowServer fragment stages. Keep the original NIR instruction order,
//! including which texture is sampled first for paired stages.
#![forbid(unsafe_code)]

mod blur;
mod capture;
mod glass;
mod hdr;
mod output;
mod sdf;

use crate::color_nir::{Builder, Def};
use crate::compositor::{RG8, X420, YCC_2P, YCC422, YCC422_YF};
use crate::stage;

pub(crate) struct Fragment<'a> {
    pub builder: Builder<'a>,
    pub key: u64,
    pub programs: [u32; 2],
    pub color: Def<'a>,
    pub uv: [Def<'a>; 2],
    pub one: Def<'a>,
    pub alpha: Def<'a>,
    pub destination: Option<Def<'a>>,
}

impl<'a> Builder<'a> {
    fn splat(self, value: Def<'a>) -> Def<'a> {
        self.vec4(value, value, value, value)
    }

    fn squared_length(self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        self.fadd(self.fmul(x, x), self.fmul(y, y))
    }

    // The stand-in's pu and pv are lengths of coordinate gradients.
    fn footprint(self, coordinate: Def<'a>) -> Def<'a> {
        let dx = self.ddx(coordinate);
        let dy = self.ddy(coordinate);
        self.fsqrt(self.squared_length(dx, dy))
    }

    fn edge_coverage(self, distance: Def<'a>, pixel: Def<'a>) -> Def<'a> {
        let b = self;
        let normalized = b.fdiv(distance, b.fmax(pixel, b.imm_float(1e-9)));
        let soft = b.fsat(b.fadd_imm(normalized, 0.5));
        let hard = b.bcsel(b.fge_imm(distance, 0.0), b.imm_float(1.0), b.imm_float(0.0));
        b.bcsel(b.flt_imm(pixel, 1e-9), hard, soft)
    }

    fn textured_input(self, kind: i32, format: i32, texel: Def<'a>, one: Def<'a>) -> Def<'a> {
        let b = self;
        // The RG8 decoder places the second byte in alpha.
        let green = b.channel(texel, if format == RG8 { 3 } else { 1 });
        let channel = |i| b.channel(texel, i);
        match kind {
            stage::XRG => b.vec4(channel(0), channel(1), channel(2), one),
            stage::SXR => b.vec4(green, channel(0), channel(3), one),
            stage::SAR => b.vec4(green, channel(0), channel(3), channel(2)),
            stage::ARA => b.vec4(channel(3), channel(2), green, channel(0)),
            stage::ARX => b.vec4(channel(3), channel(2), green, one),
            stage::AAAA => b.splat(channel(3)),
            stage::RRRR => b.splat(channel(0)),
            stage::GGGG => b.splat(green),
            stage::BBBB => b.splat(channel(2)),
            stage::INV => b.fsub(b.splat(one), texel),
            stage::AAA1 => {
                let a = channel(3);
                b.vec4(a, a, a, one)
            }
            stage::RRR1 | stage::RRRG => {
                let r = channel(0);
                b.vec4(r, r, r, if kind == stage::RRR1 { one } else { green })
            }
            _ => texel,
        }
    }
}

impl<'a> Fragment<'a> {
    // Decode the corresponding fields of pipeline.rs. Stage 0 and 1 each
    // have an input, a texture format plus filter bit, and a color program ID.
    fn kind(&self, slot: usize) -> i32 {
        ((self.key >> (5 + slot * 5)) & 31) as i32
    }

    fn format(&self, slot: usize) -> i32 {
        ((self.key >> (15 + slot * 5)) & 15) as i32
    }

    fn has_program(&self, slot: usize) -> bool {
        (self.key >> (47 + slot * 5)) & 31 != 0
    }

    fn extra(&self) -> u32 {
        ((self.key >> 35) & 31) as u32
    }

    fn sample(&self, slot: usize) -> Def<'a> {
        self.sample_at(slot, self.uv[slot])
    }

    fn sample_at(&self, slot: usize, uv: Def<'a>) -> Def<'a> {
        let linear = self.key & (1 << (19 + slot * 5)) != 0;
        let ycc_texels = self.key & (1 << 59) != 0;
        let next = self.key & (1 << (61 + slot)) != 0;
        self.builder
            .texture(slot as u32, self.format(slot))
            .sample(uv, linear, ycc_texels, next)
    }

    fn texture_color(&self, slot: usize) -> Def<'a> {
        let texel = self.sample(slot);
        if !self.has_program(slot) {
            return texel;
        }
        // Each textured stage with a program occupies one parameter block.
        let stride = self.builder.offsets().param_stride;
        let block = if slot == 1 && self.has_program(0) {
            2 * stride
        } else {
            stride
        };
        let ycc = matches!(self.format(slot), YCC422 | YCC422_YF | YCC_2P | X420);
        let premultiplied = !ycc && self.kind(slot) != stage::XRG;
        let clamp = self.key & (1 << (57 + slot)) != 0;
        self.builder
            .program(texel, self.programs[slot], block, premultiplied, clamp)
    }

    fn dst(&self) -> Def<'a> {
        self.destination
            .expect("destination reads require a tile-buffer value")
    }

    fn input(&self, slot: usize) -> Def<'a> {
        let b = self.builder;
        let kind = self.kind(slot);
        let one = b.imm_float(1.0);
        let zero = b.imm_float(0.0);
        // mfws_in_textured in mfws.h. DFR and DFA are ordinary texture
        // inputs here. Their distance decoding belongs to the SDF passes.
        if matches!(kind, stage::TEX..=stage::RRRG | stage::GGGG..=stage::RRR1 | stage::DFR..=stage::ARX)
        {
            return b.textured_input(kind, self.format(slot), self.texture_color(slot), one);
        }
        let u = b.channel(self.uv[slot], 0);
        let v = b.channel(self.uv[slot], 1);
        let offset = b.offsets().st + slot as u32 * 48;
        let coverage = match kind {
            stage::BLACK => return b.vec4(zero, zero, zero, one),
            stage::ZERO => zero,
            stage::DST => return self.dst(),
            stage::CIR => {
                let radius = b.fsqrt(b.squared_length(u, v));
                let pixel = b.fmul_imm(b.fadd(b.footprint(u), b.footprint(v)), 0.5);
                b.edge_coverage(b.fsub(one, radius), pixel)
            }
            stage::SQR => {
                let cu = b.edge_coverage(b.fsub(one, b.fabs(u)), b.footprint(u));
                let cv = b.edge_coverage(b.fsub(one, b.fabs(v)), b.footprint(v));
                b.fmul(cu, cv)
            }
            stage::RRG => b.rounded_shadow(u, v, offset),
            stage::RSD => {
                let size = b.param(2, offset);
                let dx = b.fsub(b.fabs(u), b.channel(size, 0));
                let dy = b.fsub(b.fabs(v), b.channel(size, 1));
                let distance = b.fmax(dx, dy);
                b.fsat(b.fsub(b.imm_float(0.5), distance))
            }
            stage::REF => {
                let width = b.fmax(b.fmax(b.footprint(u), b.footprint(v)), b.imm_float(1e-4));
                let distance = b.fsub(b.fmax(b.fabs(u), b.fabs(v)), one);
                b.fsat(b.fsub(b.imm_float(0.5), b.fdiv(distance, width)))
            }
            _ => one,
        };
        b.splat(coverage)
    }

    fn image(&self) -> Def<'a> {
        let b = self.builder;
        let texture_fn = ((self.key >> 31) & 15) as i32;
        if texture_fn == stage::TF_CMA {
            let color = b.fsat(self.color);
            let alpha = b.channel(color, 3);
            return b.with_alpha(b.fmul(b.channels(color, 7), alpha), alpha);
        }
        let color = self.input(0);
        if texture_fn == 0 {
            return b.fmul(color, self.color);
        }
        let scale = b.fmax(self.alpha, b.imm_float(0.0));
        let other = (texture_fn == stage::TF_MIX).then(|| self.input(1));
        b.texfn(texture_fn as u32, color, scale, other)
    }

    pub(crate) fn build(&self) -> Def<'a> {
        let b = self.builder;
        let op = (self.key & 31) as i32;
        let alpha = |slot| b.channel(self.input(slot), 3);
        match op {
            stage::IMG => self.image(),
            stage::MUA | stage::M1A => {
                let mask = alpha(1);
                let mask = if op == stage::M1A {
                    b.fsub(self.one, mask)
                } else {
                    mask
                };
                let mut tinted = b.fmul(self.input(0), self.color);
                const SB_ADC: u64 = 9;
                if (self.key >> 27) & 15 == SB_ADC {
                    tinted = b.round_rgba(tinted);
                }
                b.fmul(tinted, b.splat(mask))
            }
            stage::SHADOW => {
                let zero = b.imm_float(0.0);
                b.vec4(zero, zero, zero, alpha(0))
            }
            stage::PNC => {
                let a0 = alpha(0);
                let a1 = alpha(1);
                b.fmul(self.color, b.splat(b.fmul(a0, b.fsub(self.one, a1))))
            }
            stage::BDS => {
                let a = alpha(0);
                b.flrp(self.input(1), self.dst(), a)
            }
            stage::BVC | stage::VCM => {
                let c0 = self.input(0);
                let weight = b.fmul(b.channel(c0, 3), b.fmax(self.alpha, b.imm_float(0.0)));
                let x = if op == stage::BVC {
                    self.input(1)
                } else {
                    self.dst()
                };
                let ok = b.param(1, b.offsets().vcm_ok);
                let faint = b.fmul_imm(if op == stage::BVC { x } else { c0 }, 51.0 / 256.0);
                b.bcsel(
                    b.ine_imm(ok, 0),
                    b.vcm(b.offsets().vcm, x, weight, true),
                    faint,
                )
            }
            stage::LRP | stage::ADD => {
                let first = self.input(0);
                let second = self.input(1);
                if op == stage::LRP {
                    b.flrp(second, first, b.fsat(b.channel(self.color, 3)))
                } else {
                    b.fsat(b.fadd(second, first))
                }
            }
            stage::SPL | stage::S1A => {
                let a = alpha(0);
                let a = if op == stage::S1A {
                    b.fsub(self.one, a)
                } else {
                    a
                };
                b.fmul(self.color, b.splat(a))
            }
            stage::GLASS => self.glass(),
            stage::BLUR => self.blur(),
            stage::VBLUR => self.variable_blur(),
            stage::COPY_CLAMP => self.copy_clamp(),
            stage::GLASS_TEX => self.glass_texture(),
            stage::CS_CAP_DS => self.capture(),
            stage::CS_BLUR => self.compute_blur(),
            stage::HDR_BACKDROP_QUARTER => self.hdr_backdrop(),
            stage::SDF_OUT => self.sdf_sample(),
            stage::SDF_RIM => self.sdf_rim(),
            stage::SDF_DKF => self.sdf_highlight(),
            _ => self.color,
        }
    }
}
