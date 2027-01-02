//! Fragment inputs, tile-buffer reads, shader blending and render targets.
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment, stage};
use crate::color_nir::{Variable, VariableKind};
use crate::pipeline::ONEPASS;

const SB_HW: u32 = 0;
const SB_VCM: u32 = 5;

impl<'a> Builder<'a> {
    pub(crate) fn build_fragment(self, key: u64, programs: [u32; 2]) {
        let b = self;
        if key == ONEPASS {
            // Copy RT0 to RT1 with the same 16-bit floats as a memory copy.
            let copy = b.variable(VariableKind::Color, 1, c"copy");
            b.store(copy, b.tlb_dst(false, true, false, false, true));
            return;
        }

        let op = (key & 31) as i32;
        let xr = key & (1 << 26) != 0;
        let blend = ((key >> 27) & 15) as u32;
        let f16 = key & (1 << 40) != 0;
        let xr2p = key & (1 << 41) != 0;
        let xr1p = key & (1 << 42) != 0;
        // QuartzCore's blur weights need not sum to one. Preserve the full
        // weighted sum, including extended-range colors in RGBA16F targets.
        let raw = matches!(
            op,
            stage::SDF_OUT
                | stage::COPY_CLAMP
                | stage::CS_CAP_DS
                | stage::CS_BLUR
                | stage::BLUR
                | stage::HDR_BACKDROP_QUARTER
        ) || (f16 && key & (1 << 44) != 0);

        let uv_input = b.variable(VariableKind::Varying, 0, c"v_uv");
        let color_input = b.variable(VariableKind::Varying, 1, c"v_col");
        let target = b.variable(
            if xr {
                VariableKind::Uint
            } else {
                VariableKind::Color
            },
            0,
            c"color",
        );
        let alpha = xr2p.then(|| b.variable(VariableKind::Uint, 1, c"alpha"));
        let uv = b.load(uv_input);
        let color = b.load(color_input);
        let uv0 = b.channels(uv, 3);
        let uv1 = b.vec2(b.channel(uv, 2), b.channel(uv, 3));
        let one = b.imm_float(1.0);
        let shader_blend = blend != SB_HW || xr;
        let destination = (shader_blend || reads_destination(key, op))
            .then(|| b.tlb_dst(xr, f16, xr2p, xr1p, raw));
        let fragment = Fragment {
            builder: b,
            key,
            programs,
            color,
            uv: [uv0, uv1],
            one,
            alpha: b.fmin(b.channel(color, 3), one),
            destination,
        };
        let mut out = fragment.build();
        if op == stage::COPY_CLAMP && fragment.has_program(0) {
            let rgb = b.opcodes(b.channels(out, 7), programs[0], b.offsets().param_stride);
            out = b.with_alpha(rgb, one);
        }
        if shader_blend {
            // Bvcm uses the unclamped stage alpha as its blend weight.
            let src = if raw || blend == SB_VCM {
                out
            } else {
                b.fsat(out)
            };
            out = b.blend(blend, src, fragment.dst(), raw);
        }
        if xr {
            b.store_xr(out, fragment.dst(), target, alpha, xr1p);
        } else {
            b.store(target, if f16 && !raw { b.fsat(out) } else { out });
        }
    }

    pub(super) fn to_u8(self, value: Def<'a>) -> Def<'a> {
        let b = self;
        b.f2u32(b.fadd_imm(b.fmul_imm(b.fsat(value), 255.0), 0.5))
    }

    fn store_xr(
        self,
        out: Def<'a>,
        dst: Def<'a>,
        target: Variable<'a>,
        alpha: Option<Variable<'a>>,
        xr1p: bool,
    ) {
        let b = self;
        // Apply the Metal R8 G4 B2 A1 write mask before XR encoding.
        let mask = b.param(1, b.offsets().blend + 24);
        let channel = |i| {
            let keep = b.ieq_imm(b.iand_imm(mask, 8_u64 >> i), 0);
            b.to_u8(b.bcsel(keep, b.channel(dst, i), b.channel(out, i)))
        };
        let [r, g, blue] = [0, 1, 2].map(|i| b.iadd_imm(b.ishl_imm(channel(i), 1), 384));
        let packed = b.bit_or(b.bit_or(b.ishl_imm(r, 20), b.ishl_imm(g, 10)), blue);
        if let Some(alpha) = alpha {
            let a = channel(3);
            let black = b.imm_int((384 << 20) | (384 << 10) | 384);
            b.store(target, b.bcsel(b.ieq_imm(a, 0), black, packed));
            b.store(alpha, a);
        } else if xr1p {
            let a = channel(3);
            b.store(target, b.bcsel(b.ieq_imm(a, 0), b.imm_int(0), packed));
        } else {
            b.store(target, packed);
        }
    }
}

pub(crate) fn reads_destination(key: u64, op: i32) -> bool {
    if matches!(op, stage::BDS | stage::VCM) {
        return true;
    }
    let function = ((key >> 31) & 15) as i32;
    let second = matches!(
        op,
        stage::MUA | stage::M1A | stage::PNC | stage::BVC | stage::LRP | stage::ADD
    ) || (op == stage::IMG && function == stage::TF_MIX);
    let first = !(matches!(op, stage::COLOR | stage::GLASS | stage::BLUR | stage::VBLUR)
        || (op == stage::IMG && function == stage::TF_CMA));
    (first && ((key >> 5) & 31) as i32 == stage::DST)
        || (second && ((key >> 10) & 31) as i32 == stage::DST)
}
