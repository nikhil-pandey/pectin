//! Convert one in-bounds memory texel to Metal's four-channel result.
#![forbid(unsafe_code)]

use super::Kind::*;
use crate::sampling_nir::{Builder, Def};

impl<'a> Builder<'a> {
    fn unorm(self, word: Def<'a>, offset: u32, bits: u32) -> Def<'a> {
        let raw = self.ubitfield_extract_imm(word, offset, bits);
        self.fmul_imm(self.u2f32(raw), 1.0 / f64::from((1u32 << bits) - 1))
    }

    fn add_base(self, address: Def<'a>, base: Def<'a>) -> Def<'a> {
        if self.is_zero(base) {
            address
        } else {
            self.iadd(base, address)
        }
    }

    // Apple GPUs return (Cr, Y', Cb, 1) without colour conversion. Chroma
    // blends the current pair with its left or right neighbour at the edge
    // of the pixel, weighted 3:1 (r2/host/g422_probe).
    fn fetch_422(
        self,
        x: Def<'a>,
        y: Def<'a>,
        width: Def<'a>,
        pitch: Def<'a>,
        base: Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let row = b.add_base(b.imul(y, pitch), base);
        let pair = b.ushr_imm(x, 1);
        let odd = b.ieq_imm(b.iand_imm(x, 1), 1);
        let last = b.ushr_imm(b.iadd_imm(width, u64::MAX), 1);
        let neighbour = b.bcsel(
            odd,
            b.umin(b.iadd_imm(pair, 1), last),
            b.bcsel(b.ieq_imm(pair, 0), pair, b.iadd_imm(pair, u64::MAX)),
        );
        let read = |i| b.load(b.iadd(row, b.ishl_imm(i, 2)), 1);
        let current = read(pair);
        let other = read(neighbour);
        let (cb, cr, y0, y1) = if matches!(b.format().kind, Gbgr422) {
            (8, 24, 0, 16)
        } else {
            (0, 16, 8, 24)
        };
        let luma = b.bcsel(odd, b.unorm(current, y1, 8), b.unorm(current, y0, 8));
        let chroma = |offset| {
            b.flrp(
                b.unorm(current, offset, 8),
                b.unorm(other, offset, 8),
                b.imm_float(0.25),
            )
        };
        let cb = chroma(cb);
        let cr = chroma(cr);
        b.vec4(cr, luma, cb, b.imm_float(1.0))
    }

    // RGB10_420_2P uses the high ten bits of each 16-bit lane. Level one
    // holds CbCr. Sample its clamped neighbours with a 3:1 blend on each axis.
    fn fetch_x420(self, x: Def<'a>, y: Def<'a>, pitch: Def<'a>) -> Def<'a> {
        let b = self;
        let address = b.iadd(b.imul(y, pitch), b.ishl_imm(x, 1));
        let luma = b.ushr(
            b.load(b.iand_imm(address, !3), 1),
            b.ishl_imm(b.iand_imm(address, 2), 3),
        );
        let plane = b.mip(Some(b.imm_int(1)));
        let neighbours = |p, axis| {
            let c = b.ushr_imm(p, 1);
            let next = b.iadd(c, b.iadd_imm(b.ishl_imm(b.iand_imm(p, 1), 1), u64::MAX));
            let last = b.iadd_imm(b.channel(plane, axis), u64::MAX);
            [b.imin(c, last), b.imax(b.imin(next, last), b.imm_int(0))]
        };
        let cols = neighbours(x, 0);
        let rows = neighbours(y, 1);
        let mut sum = [b.imm_int(0), b.imm_int(0)];
        for (y, wy) in rows.into_iter().zip([3, 1]) {
            let row = b.iadd(b.channel(plane, 3), b.imul(y, b.channel(plane, 2)));
            for (x, wx) in cols.into_iter().zip([3, 1]) {
                let word = b.load(b.iadd(row, b.ishl_imm(x, 2)), 1);
                for (total, shift) in sum.iter_mut().zip([6, 22]) {
                    *total = b.iadd(
                        *total,
                        b.imul_imm(b.ubitfield_extract_imm(word, shift, 10), wx * wy),
                    );
                }
            }
        }
        let chroma = |v| b.fmul_imm(b.u2f32(v), 1.0 / (16.0 * 1023.0));
        b.vec4(
            chroma(sum[1]),
            b.unorm(luma, 6, 10),
            chroma(sum[0]),
            b.imm_float(1.0),
        )
    }

    // Byte address for stencil in UIF layout. Match v3d_get_uif_pixel_offset
    // in Mesa's v3d_tiling.c. The high layout bit selects XOR tiling.
    fn stencil_address(self, x: Def<'a>, y: Def<'a>, layout: Def<'a>) -> Def<'a> {
        let b = self;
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
        let within = b.bit_or(b.ishl_imm(b.iand_imm(y, 7), 3), b.iand_imm(x, 7));
        b.iadd(b.ishl_imm(block, 8), b.bit_or(utile, within))
    }

    fn load_texel(self, address: Def<'a>) -> Def<'a> {
        let b = self;
        match b.format().bytes {
            1 | 2 => {
                let word = b.load(b.iand_imm(address, !3), 1);
                b.ushr(word, b.imul_imm(b.iand_imm(address, 3), 8))
            }
            4 => b.load(address, 1),
            8 => b.load(address, 2),
            _ => b.load(address, 4),
        }
    }

    fn integer_channels(self, value: Def<'a>, mut channels: [Def<'a>; 4]) -> Def<'a> {
        let b = self;
        let f = b.format();
        let bits = u32::from(f.bits);
        for (i, c) in channels.iter_mut().take(f.channels.into()).enumerate() {
            let at = i as u32 * bits;
            let word = if f.bytes > 4 {
                b.channel(value, at / 32)
            } else {
                value
            };
            *c = if matches!(f.kind, Snorm) {
                let max = (1 << (bits - 1)) - 1;
                let raw = b.ibitfield_extract_imm(word, at % 32, bits);
                b.fmul_imm(b.i2f32(b.imax(raw, b.imm_int(-max))), 1.0 / f64::from(max))
            } else if bits == 32 {
                word
            } else if f.signed != 0 {
                b.ibitfield_extract_imm(word, at % 32, bits)
            } else {
                b.ubitfield_extract_imm(word, at % 32, bits)
            };
        }
        let [r, g, blue, a] = channels;
        b.vec4(r, g, blue, a)
    }

    pub(crate) fn fetch(
        self,
        mut x: Def<'a>,
        mut y: Def<'a>,
        width: Def<'a>,
        pitch: Def<'a>,
        base: Def<'a>,
    ) -> Def<'a> {
        let b = self;
        let f = b.format();
        match f.kind {
            X420 => return b.fetch_x420(x, y, pitch),
            Gbgr422 | Bgrg422 => return b.fetch_422(x, y, width, pitch, base),
            _ => {}
        }
        let tx = b.iand_imm(x, 3);
        let ty = b.iand_imm(y, 3);
        if f.block_compressed() {
            x = b.ushr_imm(x, 2);
            y = b.ushr_imm(y, 2);
        }
        let relative = if matches!(f.kind, S8) {
            b.stencil_address(x, y, pitch)
        } else {
            b.iadd(b.imul(y, pitch), b.imul_imm(x, f.bytes.into()))
        };
        let address = b.add_base(relative, base);
        let zero = b.imm_float(0.0);
        let one = b.imm_float(1.0);
        let w = b.load_texel(address);
        let unpack_pair = |v| {
            if matches!(f.kind, Rgba16F | Rg16F | R16F) {
                b.unpack_half_2x16(v)
            } else {
                b.unpack_unorm_2x16(v)
            }
        };
        let rg = |v| b.vec4(b.channel(v, 0), b.channel(v, 1), zero, one);
        let rgb = |v| b.vec4(b.channel(v, 0), b.channel(v, 1), b.channel(v, 2), one);
        let value = match f.kind {
            Rgba8 => b.unpack_unorm_4x8(w),
            Bgra8 => {
                let v = b.unpack_unorm_4x8(w);
                b.vec4(
                    b.channel(v, 2),
                    b.channel(v, 1),
                    b.channel(v, 0),
                    b.channel(v, 3),
                )
            }
            R8 => b.vec4(b.unorm(w, 0, 8), zero, zero, one),
            A8 => b.vec4(zero, zero, zero, b.unorm(w, 0, 8)),
            Rg8 => b.vec4(b.unorm(w, 0, 8), b.unorm(w, 8, 8), zero, one),
            Rgba16F | Rgba16Un => {
                let lo = unpack_pair(b.channel(w, 0));
                let hi = unpack_pair(b.channel(w, 1));
                b.vec4(
                    b.channel(lo, 0),
                    b.channel(lo, 1),
                    b.channel(hi, 0),
                    b.channel(hi, 1),
                )
            }
            Rg16Ui => b.vec4(
                b.iand_imm(w, 65535),
                b.ushr_imm(w, 16),
                b.imm_int(0),
                b.imm_int(1),
            ),
            R32Ui | S8 => {
                let r = if matches!(f.kind, S8) {
                    b.iand_imm(w, 255)
                } else {
                    w
                };
                b.vec4(r, b.imm_int(0), b.imm_int(0), b.imm_int(1))
            }
            Rgb10A2Ui => b.vec4(
                b.ubitfield_extract_imm(w, 0, 10),
                b.ubitfield_extract_imm(w, 10, 10),
                b.ubitfield_extract_imm(w, 20, 10),
                b.ushr_imm(w, 30),
            ),
            Int => b.integer_channels(w, [b.imm_int(0), b.imm_int(0), b.imm_int(0), b.imm_int(1)]),
            Snorm => b.integer_channels(w, [zero, zero, zero, one]),
            Rg16F | Rg16Un => rg(unpack_pair(w)),
            R16F | R16Un => b.vec4(b.channel(unpack_pair(w), 0), zero, zero, one),
            Rgba32F => w,
            Rg32F => rg(w),
            R32F => b.vec4(w, zero, zero, one),
            // Depth reads replicate the depth into RGB on Apple GPUs.
            D32F => b.vec4(w, w, w, one),
            D16 => {
                let d = b.channel(b.unpack_unorm_2x16(w), 0);
                b.vec4(d, d, d, one)
            }
            Rgb10A2 => {
                let r = b.unorm(w, 0, 10);
                let g = b.unorm(w, 10, 10);
                let blue = b.unorm(w, 20, 10);
                let a = b.unorm(w, 30, 2);
                if f.metal == 94 {
                    b.vec4(blue, g, r, a)
                } else {
                    b.vec4(r, g, blue, a)
                }
            }
            Packed16 => {
                let mut c = [zero, zero, zero, one];
                for (value, [at, bits]) in c.iter_mut().zip(f.packed) {
                    if bits != 0 {
                        *value = b.unorm(w, at.into(), bits.into());
                    }
                }
                b.vec4(c[0], c[1], c[2], c[3])
            }
            Bc => b.bc(f.channels.into(), f.signed != 0, w, tx, ty),
            Rgb9E5 => rgb(b.format_unpack_r9g9b9e5(w)),
            Rg11B10F => rgb(b.format_unpack_11f11f10f(w)),
            Astc | Etc | Gbgr422 | Bgrg422 | X420 => b.imm_vec4(0.0, 0.0, 0.0, 0.0),
        };
        if f.srgb == 0 {
            return value;
        }
        let rgb = b.format_srgb_to_linear(b.trim(value, 3));
        b.vec4(
            b.channel(rgb, 0),
            b.channel(rgb, 1),
            b.channel(rgb, 2),
            b.channel(value, 3),
        )
    }
}
