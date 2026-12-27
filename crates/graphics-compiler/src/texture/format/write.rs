//! Convert Metal write values to the words stored in texture memory.
#![forbid(unsafe_code)]

use super::Kind::*;
use crate::sampling_nir::{Builder, Def};

impl<'a> Builder<'a> {
    fn packed_integers(self, channels: [Def<'a>; 4]) -> Def<'a> {
        let b = self;
        let f = b.format();
        let bits = u32::from(f.bits);
        let mut words = [None; 4];
        for (i, value) in channels.into_iter().take(f.channels.into()).enumerate() {
            let at = i as u32 * bits;
            let mut q = value;
            if bits < 32 {
                let mask = (1u64 << bits) - 1;
                let max = (1 << (bits - 1)) - 1;
                q = if matches!(f.kind, Snorm) {
                    let clamped = b.fmin(b.fmax(value, b.imm_float(-1.0)), b.imm_float(1.0));
                    let scaled = b.fround_even(b.fmul_imm(clamped, f64::from(max)));
                    b.iand_imm(b.f2i32(scaled), mask)
                } else if f.signed != 0 {
                    // Out-of-range integers take the nearest representable value.
                    let clamped = b.imin(b.imax(value, b.imm_int(-max - 1)), b.imm_int(max));
                    b.iand_imm(clamped, mask)
                } else {
                    b.umin(value, b.imm_int(mask as i32))
                };
                q = b.ishl_imm(q, at % 32);
            }
            let slot = &mut words[(at / 32) as usize];
            *slot = Some(slot.map_or(q, |word| b.bit_or(word, q)));
        }
        let word = |i: usize| words[i].expect("format channels cover each packed word");
        match f.bytes {
            16 => b.vec4(word(0), word(1), word(2), word(3)),
            8 => b.vec2(word(0), word(1)),
            _ => b.mov(word(0)),
        }
    }

    fn packed_rgb10(self, value: Def<'a>) -> Def<'a> {
        let b = self;
        let saturated = b.fsat(value);
        let quantize = |i, max| b.f2u32(b.fround_even(b.fmul_imm(b.channel(saturated, i), max)));
        let r = quantize(0, 1023.0);
        let g = quantize(1, 1023.0);
        let blue = quantize(2, 1023.0);
        let a = quantize(3, 3.0);
        b.bit_or(
            b.bit_or(r, b.ishl_imm(g, 10)),
            b.bit_or(b.ishl_imm(blue, 20), b.ishl_imm(a, 30)),
        )
    }

    pub(crate) fn write_at(self, index: Def<'a>, address: Def<'a>, mut value: Def<'a>) {
        let b = self;
        let f = b.format();
        if f.srgb != 0 {
            let rgb = b.format_linear_to_srgb(b.fsat(b.trim(value, 3)));
            value = b.vec4(
                b.channel(rgb, 0),
                b.channel(rgb, 1),
                b.channel(rgb, 2),
                b.channel(value, 3),
            );
        }
        let channels = [
            b.channel(value, 0),
            b.channel(value, 1),
            b.channel(value, 2),
            b.channel(value, 3),
        ];
        let [r, g, blue, a] = channels;
        let pair = |x, y| b.pack_unorm_2x16(b.vec2(x, y));
        let packed = match f.kind {
            Rgba8 | Rg8 => b.pack_unorm_4x8(value),
            Bgra8 => b.pack_unorm_4x8(b.vec4(blue, g, r, a)),
            Rgba16F => b.vec2(
                b.pack_half_2x16_split(r, g),
                b.pack_half_2x16_split(blue, a),
            ),
            Rg16F => b.pack_half_2x16_split(r, g),
            R16F => b.pack_half_2x16_split(r, b.imm_float(0.0)),
            Rgba32F => value,
            Rg32F => b.vec2(r, g),
            Rgb10A2Ui => {
                let mut word = b.ishl_imm(b.umin_imm(a, 3), 30);
                for (v, shift) in [r, g, blue].into_iter().zip([0, 10, 20]) {
                    word = b.bit_or(word, b.ishl_imm(b.umin_imm(v, 1023), shift));
                }
                word
            }
            Rg16Ui => b.bit_or(
                b.umin(r, b.imm_int(65535)),
                b.ishl_imm(b.umin(g, b.imm_int(65535)), 16),
            ),
            R32F | R32Ui | D32F => r,
            Int | Snorm => b.packed_integers(channels),
            R8 | A8 => {
                let first = if matches!(f.kind, A8) { a } else { r };
                b.pack_unorm_4x8(b.vec4(first, g, blue, a))
            }
            Rgba16Un => b.vec2(pair(r, g), pair(blue, a)),
            Rg16Un => pair(r, g),
            R16Un | D16 => pair(r, r),
            Rgb10A2 => {
                if f.metal == 94 {
                    value = b.vec4(blue, g, r, a);
                }
                b.packed_rgb10(value)
            }
            Packed16 => {
                let mut word = b.imm_int(0);
                for (v, [at, bits]) in channels.into_iter().zip(f.packed) {
                    let max = (1u32 << bits) - 1;
                    let q = b.f2u32(b.fround_even(b.fmul_imm(b.fsat(v), f64::from(max))));
                    word = b.bit_or(word, b.ishl_imm(q, at.into()));
                }
                word
            }
            Rgb9E5 => b.format_pack_r9g9b9e5(value),
            Rg11B10F => b.format_pack_11f11f10f(value),
            // No SSBO store is emitted for read-only formats.
            Gbgr422 | Bgrg422 | X420 | S8 | Astc | Etc | Bc => return,
        };
        b.store(index, address, packed, f.bytes());
    }
}
