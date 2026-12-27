//! BGR10_XR fragment I/O uses a single unsigned tile word with no alpha.
#![forbid(unsafe_code)]

use crate::sampling_nir::{Alu, Def};

pub(crate) fn valid_store(is_float: bool, components: u8, bits: u8, write_mask: u32) -> bool {
    // The shader must supply every RGB lane even when Metal masks some of them.
    is_float && components >= 3 && bits == 32 && write_mask & 0b111 == 0b111
}

impl<'a> Alu<'a> {
    fn xr_half(self, value: Def<'a>) -> Def<'a> {
        let pair = self.pack_half_2x16_split(value, self.imm_float(0.0));
        self.channel(self.unpack_half_2x16(pair), 0)
    }

    pub(crate) fn xr_load(self, component: u32) -> Def<'a> {
        // The original pass emits this constant even for RGB, before DCE.
        let alpha = self.imm_float(1.0);
        if component >= 3 {
            return alpha;
        }
        let word = self.tile_word(self.imm_int(0));
        let code = self.iand_imm(self.ushr_imm(word, 20 - 10 * component), 1023);
        // Exhaustive M5 Max tile reads map both 1022 and 1023 to
        // +1.2509765625 after half-precision conversion.
        let code = self.umin(code, self.imm_int(1022));
        let value = self.i2f32(self.iadd_imm(code, -384_i64 as u64));
        self.xr_half(self.fmul_imm(value, f64::from(1.0_f32 / 510.0)))
    }

    pub(crate) fn xr_store(self, rgba: Def<'a>, mask: u32) -> Def<'a> {
        let mut word = self.imm_int(0);
        let mut keep = 0;
        for component in 0..3 {
            // Metal write masks start at bit 3 for red. The tile word
            // stores red, green and blue at bits 20, 10 and 0.
            let shift = 20 - 10 * component;
            if mask & (8 >> component) == 0 {
                keep |= 1023 << shift;
                continue;
            }
            let value = self.xr_half(self.channel(rgba, component));
            let code = self.fadd_imm(self.fmul_imm(value, 510.0), 384.0);
            let code = self.fmin(self.fmax(code, self.imm_float(0.0)), self.imm_float(1023.0));
            let bits = self.f2u32(self.fround_even(code));
            word = self.bit_or(word, self.ishl_imm(bits, shift));
        }
        if keep != 0 {
            let dst = self.tile_word(self.imm_int(0));
            word = self.bit_or(word, self.iand_imm(dst, keep));
        }
        word
    }
}
