//! Unpack one in-bounds pixel. The 422 and 420 chroma reconstruction
//! follows the original Apple GPU measurements recorded in mfcs.c.
use super::super::Kind::*;
use super::{Def, Memory};

impl<'a> Memory<'a> {
    fn unorm8(self, word: Def<'a>, byte: u32) -> Def<'a> {
        let b = self.b;
        b.fmul_imm(
            b.u2f32(b.ubitfield_extract_imm(word, 8 * byte, 8)),
            1. / 255.,
        )
    }

    fn fetch_422(
        self,
        x: Def<'a>,
        y: Def<'a>,
        w: Def<'a>,
        pitch: Def<'a>,
        base: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let mut row = b.imul(y, pitch);
        if !b.is_zero(base) {
            row = b.iadd(base, row);
        }
        let pair = b.ushr_imm(x, 1);
        let odd = b.ieq_imm(b.iand_imm(x, 1), 1);
        let last = b.ushr_imm(b.iadd_imm(w, u64::MAX), 1);
        let neighbor = b.bcsel(
            odd,
            b.umin(b.iadd_imm(pair, 1), last),
            b.bcsel(b.ieq_imm(pair, 0), pair, b.iadd_imm(pair, u64::MAX)),
        );
        let w0 = b.reference_load(b.iadd(row, b.ishl_imm(pair, 2)), 1);
        let w1 = b.reference_load(b.iadd(row, b.ishl_imm(neighbor, 2)), 1);
        let [cb, cr, y0, y1] = if matches!(b.format().kind, Gbgr422) {
            [1, 3, 0, 2]
        } else {
            [0, 2, 1, 3]
        };
        let luma = b.bcsel(odd, self.unorm8(w0, y1), self.unorm8(w0, y0));
        let blue = b.flrp(self.unorm8(w0, cb), self.unorm8(w1, cb), b.imm_float(0.25));
        let red = b.flrp(self.unorm8(w0, cr), self.unorm8(w1, cr), b.imm_float(0.25));
        b.vec4(red, luma, blue, b.imm_float(1.))
    }

    fn fetch_420(self, x: Def<'a>, y: Def<'a>, pitch: Def<'a>) -> Def<'a> {
        let b = self.b;
        let addr = b.iadd(b.imul(y, pitch), b.ishl_imm(x, 1));
        let luma = b.ushr(
            b.reference_load(b.iand_imm(addr, !3), 1),
            b.ishl_imm(b.iand_imm(addr, 2), 3),
        );
        let plane = self.mip(Some(b.imm_int(1)));
        let [cols, rows] = [(0, x), (1, y)].map(|(i, p)| {
            let c = b.ushr_imm(p, 1);
            let next = b.iadd(c, b.iadd_imm(b.ishl_imm(b.iand_imm(p, 1), 1), u64::MAX));
            let last = b.iadd_imm(b.channel(plane, i), u64::MAX);
            [b.imin(c, last), b.imax(b.imin(next, last), b.imm_int(0))]
        });
        let mut sum = [b.imm_int(0), b.imm_int(0)];
        for (j, r) in rows.into_iter().enumerate() {
            let row = b.iadd(b.channel(plane, 3), b.imul(r, b.channel(plane, 2)));
            for (i, c) in cols.into_iter().enumerate() {
                let word = b.reference_load(b.iadd(row, b.ishl_imm(c, 2)), 1);
                for (k, acc) in sum.iter_mut().enumerate() {
                    let weight = [3, 1][i] * [3, 1][j];
                    *acc = b.iadd(
                        *acc,
                        b.imul_imm(b.ubitfield_extract_imm(word, 16 * k as u32 + 6, 10), weight),
                    );
                }
            }
        }
        b.vec4(
            b.fmul_imm(b.u2f32(sum[1]), 1. / (16. * 1023.)),
            b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(luma, 6, 10)), 1. / 1023.),
            b.fmul_imm(b.u2f32(sum[0]), 1. / (16. * 1023.)),
            b.imm_float(1.),
        )
    }

    // Byte offset for S8, matching v3d_get_uif_pixel_offset in Mesa's v3d_tiling.c.
    fn stencil(self, x: Def<'a>, y: Def<'a>, layout: Def<'a>) -> Def<'a> {
        let b = self.b;
        let rows = b.iand_imm(layout, 0x7fff_ffff);
        let xor = b.ushr_imm(layout, 31);
        let bx = b.ushr_imm(x, 4);
        let by = b.ushr_imm(y, 4);
        let column = b.ushr_imm(bx, 2);
        let by = b.ixor(by, b.ishl_imm(b.bit_and(b.iand_imm(column, 1), xor), 4));
        let block = b.iadd(
            b.imul(column, b.ishl_imm(b.iadd_imm(rows, u64::MAX), 2)),
            b.iadd(bx, b.ishl_imm(by, 2)),
        );
        let utile = b.bit_or(
            b.ishl_imm(b.iand_imm(y, 8), 4),
            b.ishl_imm(b.iand_imm(x, 8), 3),
        );
        let inner = b.bit_or(b.ishl_imm(b.iand_imm(y, 7), 3), b.iand_imm(x, 7));
        b.iadd(b.ishl_imm(block, 8), b.bit_or(utile, inner))
    }

    pub(super) fn fetch(
        self,
        mut x: Def<'a>,
        mut y: Def<'a>,
        width: Def<'a>,
        pitch: Def<'a>,
        base: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let f = b.format();
        if matches!(f.kind, X420) {
            return self.fetch_420(x, y, pitch);
        }
        if f.subsampled != 0 {
            return self.fetch_422(x, y, width, pitch, base);
        }
        let tx = b.iand_imm(x, 3);
        let ty = b.iand_imm(y, 3);
        if matches!(f.kind, Bc) {
            x = b.ushr_imm(x, 2);
            y = b.ushr_imm(y, 2);
        }
        let mut address = if matches!(f.kind, S8) {
            self.stencil(x, y, pitch)
        } else {
            b.iadd(b.imul(y, pitch), b.imul_imm(x, f.bytes.into()))
        };
        if !b.is_zero(base) {
            address = b.iadd(base, address);
        }
        let zero = b.imm_float(0.);
        let one = b.imm_float(1.);
        let word = match f.bytes {
            1 | 2 => {
                let aligned = b.iand_imm(address, !3);
                let v = b.reference_load(aligned, 1);
                b.ushr(v, b.imul_imm(b.iand_imm(address, 3), 8))
            }
            4 => b.reference_load(address, 1),
            8 => b.reference_load(address, 2),
            _ => b.reference_load(address, 4),
        };
        let mut result = match f.kind {
            Rgba8 => b.unpack_unorm_4x8(word),
            Bgra8 => {
                let c = b.unpack_unorm_4x8(word);
                b.vec4(
                    b.channel(c, 2),
                    b.channel(c, 1),
                    b.channel(c, 0),
                    b.channel(c, 3),
                )
            }
            R8 => b.vec4(self.unorm8(word, 0), zero, zero, one),
            A8 => b.vec4(zero, zero, zero, self.unorm8(word, 0)),
            Rg8 => b.vec4(self.unorm8(word, 0), self.unorm8(word, 1), zero, one),
            Rgba16F | Rgba16Un => {
                let unpack = |d| {
                    if matches!(f.kind, Rgba16F) {
                        b.unpack_half_2x16(d)
                    } else {
                        b.unpack_unorm_2x16(d)
                    }
                };
                let lo = unpack(b.channel(word, 0));
                let hi = unpack(b.channel(word, 1));
                b.vec4(
                    b.channel(lo, 0),
                    b.channel(lo, 1),
                    b.channel(hi, 0),
                    b.channel(hi, 1),
                )
            }
            Rg16Ui => b.vec4(
                b.iand_imm(word, 65535),
                b.ushr_imm(word, 16),
                b.imm_int(0),
                b.imm_int(1),
            ),
            R32Ui => b.vec4(word, b.imm_int(0), b.imm_int(0), b.imm_int(1)),
            S8 => b.vec4(
                b.iand_imm(word, 255),
                b.imm_int(0),
                b.imm_int(0),
                b.imm_int(1),
            ),
            Rgb10A2Ui => b.vec4(
                b.ubitfield_extract_imm(word, 0, 10),
                b.ubitfield_extract_imm(word, 10, 10),
                b.ubitfield_extract_imm(word, 20, 10),
                b.ushr_imm(word, 30),
            ),
            Int => {
                let mut c = [b.imm_int(0), b.imm_int(0), b.imm_int(0), b.imm_int(1)];
                let bits = u32::from(f.bits);
                for (i, component) in c[..f.channels as usize].iter_mut().enumerate() {
                    let bit = i as u32 * bits;
                    let source = if f.bytes > 4 {
                        b.channel(word, bit / 32)
                    } else {
                        word
                    };
                    *component = if bits == 32 {
                        source
                    } else if f.signed != 0 {
                        b.ibitfield_extract_imm(source, bit % 32, bits)
                    } else {
                        b.ubitfield_extract_imm(source, bit % 32, bits)
                    };
                }
                b.vec4(c[0], c[1], c[2], c[3])
            }
            Rg16F | Rg16Un => {
                let c = if matches!(f.kind, Rg16F) {
                    b.unpack_half_2x16(word)
                } else {
                    b.unpack_unorm_2x16(word)
                };
                b.vec4(b.channel(c, 0), b.channel(c, 1), zero, one)
            }
            R16F => b.vec4(b.channel(b.unpack_half_2x16(word), 0), zero, zero, one),
            Rgba32F => word,
            Rg32F => b.vec4(b.channel(word, 0), b.channel(word, 1), zero, one),
            R32F => b.vec4(word, zero, zero, one),
            R16Un => b.vec4(b.channel(b.unpack_unorm_2x16(word), 0), zero, zero, one),
            D32F => b.vec4(word, word, word, one),
            D16 => {
                let d = b.channel(b.unpack_unorm_2x16(word), 0);
                b.vec4(d, d, d, one)
            }
            Rgb10A2 => {
                let mut c = [zero; 4];
                for i in 0..3 {
                    let at = if f.metal == 94 { 2 - i } else { i };
                    c[at] = b.fmul_imm(
                        b.u2f32(b.ubitfield_extract_imm(word, i as u32 * 10, 10)),
                        1. / 1023.,
                    );
                }
                c[3] = b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(word, 30, 2)), 1. / 3.);
                b.vec4(c[0], c[1], c[2], c[3])
            }
            Snorm => {
                let mut c = [zero, zero, zero, one];
                let bits = u32::from(f.bits);
                let max = (1i32 << (bits - 1)) - 1;
                for (i, component) in c[..f.channels as usize].iter_mut().enumerate() {
                    let bit = i as u32 * bits;
                    let source = if f.bytes == 8 {
                        b.channel(word, bit / 32)
                    } else {
                        word
                    };
                    let v = b.ibitfield_extract_imm(source, bit % 32, bits);
                    *component =
                        b.fmul_imm(b.i2f32(b.imax(v, b.imm_int(-max))), 1. / f64::from(max));
                }
                b.vec4(c[0], c[1], c[2], c[3])
            }
            Packed16 => {
                let mut c = [zero, zero, zero, one];
                for (component, [at, bits]) in c.iter_mut().zip(f.packed) {
                    if bits != 0 {
                        let scale = 1. / f64::from((1i32 << bits) - 1);
                        *component = b.fmul_imm(
                            b.u2f32(b.ubitfield_extract_imm(word, at.into(), bits.into())),
                            scale,
                        );
                    }
                }
                b.vec4(c[0], c[1], c[2], c[3])
            }
            Bc => b.bc(f.channels.into(), f.signed != 0, word, tx, ty),
            Rgb9E5 | Rg11B10F => {
                let c = if matches!(f.kind, Rgb9E5) {
                    b.format_unpack_r9g9b9e5(word)
                } else {
                    b.format_unpack_11f11f10f(word)
                };
                b.vec4(b.channel(c, 0), b.channel(c, 1), b.channel(c, 2), one)
            }
            _ => b.imm_vec4(0., 0., 0., 0.),
        };
        if f.srgb != 0 {
            let rgb = b.format_srgb_to_linear(b.trim(result, 3));
            result = b.vec4(
                b.channel(rgb, 0),
                b.channel(rgb, 1),
                b.channel(rgb, 2),
                b.channel(result, 3),
            );
        }
        result
    }
}
