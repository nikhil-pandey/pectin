//! Texel stores and channel packing from the original memory reference.
use super::super::Kind::*;
use super::{Def, Memory};

impl<'a> Memory<'a> {
    pub(crate) fn write_at(self, index: Def<'a>, address: Def<'a>, mut value: Def<'a>) {
        let b = self.b;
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
        let c = [0, 1, 2, 3].map(|i| b.channel(value, i));
        let bgra = || b.vec4(c[2], c[1], c[0], c[3]);
        let (packed, bytes) = match f.kind {
            Rgba8 => (b.pack_unorm_4x8(value), 4),
            Bgra8 => (b.pack_unorm_4x8(bgra()), 4),
            Rgba16F => (
                b.vec2(
                    b.pack_half_2x16_split(c[0], c[1]),
                    b.pack_half_2x16_split(c[2], c[3]),
                ),
                8,
            ),
            Rg16F => (b.pack_half_2x16_split(c[0], c[1]), 4),
            R16F => (b.pack_half_2x16_split(c[0], b.imm_float(0.)), 2),
            Rgba32F => (value, 16),
            Rg32F => (b.vec2(c[0], c[1]), 8),
            Rgb10A2Ui => {
                let mut word = b.ishl_imm(b.umin_imm(c[3], 3), 30);
                for (i, &v) in c[..3].iter().enumerate() {
                    word = b.bit_or(word, b.ishl_imm(b.umin_imm(v, 1023), i as u32 * 10));
                }
                (word, 4)
            }
            Rg16Ui => (
                b.bit_or(
                    b.umin(c[0], b.imm_int(65535)),
                    b.ishl_imm(b.umin(c[1], b.imm_int(65535)), 16),
                ),
                4,
            ),
            R32F | R32Ui | D32F => (c[0], 4),
            Int => {
                let mut words = [None; 4];
                let bits = u32::from(f.bits);
                for (i, &v) in c[..f.channels as usize].iter().enumerate() {
                    let bit = i as u32 * bits;
                    let mut q = v;
                    if bits < 32 {
                        q = if f.signed != 0 {
                            let hi = (1 << (bits - 1)) - 1;
                            let clamped = b.imin(b.imax(q, b.imm_int(-hi - 1)), b.imm_int(hi));
                            b.iand_imm(clamped, (1 << bits) - 1)
                        } else {
                            b.umin(q, b.imm_int((1 << bits) - 1))
                        };
                        q = b.ishl_imm(q, bit % 32);
                    }
                    let at = &mut words[(bit / 32) as usize];
                    *at = Some(at.map_or(q, |prev| b.bit_or(prev, q)));
                }
                let packed = match f.bytes {
                    16 => b.vec4(
                        words[0].unwrap(),
                        words[1].unwrap(),
                        words[2].unwrap(),
                        words[3].unwrap(),
                    ),
                    8 => b.vec2(words[0].unwrap(), words[1].unwrap()),
                    _ => b.mov(words[0].unwrap()),
                };
                (packed, f.bytes.into())
            }
            R8 | A8 => {
                let r = if matches!(f.kind, A8) { c[3] } else { c[0] };
                (b.pack_unorm_4x8(b.vec4(r, c[1], c[2], c[3])), 1)
            }
            Rg8 => (b.pack_unorm_4x8(value), 2),
            Rgba16Un => (
                b.vec2(
                    b.pack_unorm_2x16(b.vec2(c[0], c[1])),
                    b.pack_unorm_2x16(b.vec2(c[2], c[3])),
                ),
                8,
            ),
            Rg16Un => (b.pack_unorm_2x16(b.vec2(c[0], c[1])), 4),
            R16Un | D16 => (b.pack_unorm_2x16(b.vec2(c[0], c[0])), 2),
            Rgb10A2 => {
                let s = b.fsat(if f.metal == 94 { bgra() } else { value });
                let q = [0, 1, 2, 3].map(|i| {
                    let scale = if i < 3 { 1023. } else { 3. };
                    b.f2u32(b.fround_even(b.fmul_imm(b.channel(s, i), scale)))
                });
                (
                    b.bit_or(
                        b.bit_or(q[0], b.ishl_imm(q[1], 10)),
                        b.bit_or(b.ishl_imm(q[2], 20), b.ishl_imm(q[3], 30)),
                    ),
                    4,
                )
            }
            Snorm => {
                let mut words = [None; 2];
                let bits = u32::from(f.bits);
                let max = (1i32 << (bits - 1)) - 1;
                for (i, &v) in c[..f.channels as usize].iter().enumerate() {
                    let q = b.fmin(b.fmax(v, b.imm_float(-1.)), b.imm_float(1.));
                    let q = b.iand_imm(
                        b.f2i32(b.fround_even(b.fmul_imm(q, max.into()))),
                        (1 << bits) - 1,
                    );
                    let bit = i as u32 * bits;
                    let q = b.ishl_imm(q, bit % 32);
                    let at = &mut words[(bit / 32) as usize];
                    *at = Some(at.map_or(q, |prev| b.bit_or(prev, q)));
                }
                let packed = if f.bytes == 8 {
                    b.vec2(words[0].unwrap(), words[1].unwrap())
                } else {
                    b.mov(words[0].unwrap())
                };
                (packed, f.bytes.into())
            }
            Packed16 => {
                let mut word = b.imm_int(0);
                for (v, [at, bits]) in c.into_iter().zip(f.packed) {
                    let scale = f64::from((1i32 << bits) - 1);
                    let q = b.f2u32(b.fround_even(b.fmul_imm(b.fsat(v), scale)));
                    word = b.bit_or(word, b.ishl_imm(q, at.into()));
                }
                (word, 2)
            }
            Rgb9E5 => (b.format_pack_r9g9b9e5(value), 4),
            Rg11B10F => (b.format_pack_11f11f10f(value), 4),
            _ => return,
        };
        b.store(index, address, packed, bytes);
    }

    pub(crate) fn write(
        self,
        dimension: u32,
        array: bool,
        coord: Def<'a>,
        lod: Def<'a>,
        mut value: Def<'a>,
    ) {
        let b = self.b;
        let y = if dimension == 0 {
            b.imm_int(0)
        } else {
            b.channel(coord, 1)
        };
        let layer = (array || matches!(dimension, 2 | 3))
            .then(|| b.channel(coord, if dimension == 0 { 1 } else { 2 }));
        if b.swizzle != 0 {
            // A store uses the first source naming each output channel.
            let mut channels = [None; 4];
            for (i, swizzle) in b.swizzle.to_le_bytes().into_iter().enumerate() {
                if (2..=5).contains(&swizzle) {
                    channels[(swizzle - 2) as usize]
                        .get_or_insert_with(|| b.channel(value, i as u32));
                }
            }
            let [r, g, blue, a] =
                [0, 1, 2, 3].map(|i| channels[i].unwrap_or_else(|| b.channel(value, i as u32)));
            value = b.vec4(r, g, blue, a);
        }
        let x = b.channel(coord, 0);
        let pr = self.mip(Some(lod));
        let mut inside = b.iand(b.ult(x, b.channel(pr, 0)), b.ult(y, b.channel(pr, 1)));
        if let Some(layer) = layer {
            inside = b.iand(inside, b.ult(layer, self.layers(dimension == 2, Some(lod))));
        }
        b.when(inside, || {
            let mut address = b.iadd(
                b.imul(y, b.channel(pr, 2)),
                b.imul_imm(x, b.format().bytes.into()),
            );
            let base =
                self.layer_offset(b.channel(pr, 3), layer, b.channel(pr, 1), b.channel(pr, 2));
            if !b.is_zero(base) {
                address = b.iadd(base, address);
            }
            self.write_at(b.imm_int(32 + b.slot() as i32), address, value);
        });
    }
}
