//! WindowServer texture and tile-buffer reads. All coordinates, sizes, pitches
//! and pixel values below are NIR definitions owned by the current shader.
#![forbid(unsafe_code)]

mod ycc;

use crate::color_nir::{Builder, Def};
use crate::compositor::{
    BGR10A2, BGRA8, RG8, RGBA8, RGBA16F, RGBA16F_RAW, RGBA16U, X420, XR10, XR10_1P, XR10_2P,
    YCC_2P, YCC422, YCC422_YF,
};

#[derive(Clone, Copy)]
pub(crate) struct Texture<'a> {
    builder: Builder<'a>,
    slot: u32,
    format: i32,
}

#[derive(Clone, Copy)]
pub(crate) struct Level<'a> {
    texture: Texture<'a>,
    width: Def<'a>,
    height: Def<'a>,
    pitch: Def<'a>,
    base: Option<Def<'a>>,
}

impl<'a> Builder<'a> {
    pub(crate) fn texture(self, slot: u32, format: i32) -> Texture<'a> {
        assert!(slot < 2);
        Texture {
            builder: self,
            slot,
            format,
        }
    }

    pub(crate) fn transparent(self) -> Def<'a> {
        self.imm_vec4(0.0, 0.0, 0.0, 0.0)
    }

    pub(crate) fn unorm8(self, code: Def<'a>) -> Def<'a> {
        self.fmul_imm(self.u2f32(code), 1.0 / 255.0)
    }

    fn byte(self, word: Def<'a>, shift: u32) -> Def<'a> {
        self.iand_imm(self.ushr_imm(word, shift), 255)
    }

    fn xr10_u8(self, word: Def<'a>, shift: u32) -> Def<'a> {
        // BGR10_XR maps code 384 to 0 and 894 to 255.
        let b = self;
        let code = b.iand_imm(b.ushr_imm(word, shift), 1023);
        let value = b.ushr_imm(b.imax(b.iadd_imm(code, -384), b.imm_int(0)), 1);
        b.umin(value, b.imm_int(255))
    }

    fn xr10(self, word: Def<'a>, alpha: Option<Def<'a>>) -> Def<'a> {
        let b = self;
        let [r, g, blue] = [20, 10, 0].map(|shift| b.unorm8(b.xr10_u8(word, shift)));
        if let Some(a) = alpha {
            let rgba = b.vec4(r, g, blue, b.unorm8(a));
            b.bcsel(b.ieq_imm(a, 0), b.transparent(), rgba)
        } else {
            b.vec4(r, g, blue, b.imm_float(1.0))
        }
    }

    fn xr10_one_plane(self, word: Def<'a>, tile_buffer: bool) -> Def<'a> {
        let b = self;
        let [r, g, blue] = [20, 10, 0].map(|shift| b.xr10_u8(word, shift));
        let dark = || {
            let low = |code| b.ult(code, b.imm_int(4));
            b.iand(b.iand(low(r), low(g)), low(blue))
        };
        // Preserve instruction order in both shader builders.
        let transparent = if tile_buffer {
            b.ior(b.ieq_imm(word, 0), dark())
        } else {
            let black = dark();
            b.ior(b.ieq_imm(word, 0), black)
        };
        let color = b.vec4(b.unorm8(r), b.unorm8(g), b.unorm8(blue), b.imm_float(1.0));
        b.bcsel(transparent, b.transparent(), color)
    }

    pub(crate) fn tlb_dst(self, xr: bool, f16: bool, xr2p: bool, xr1p: bool, raw: bool) -> Def<'a> {
        let b = self;
        if xr2p {
            let word = b.tlb_color(0, 0);
            let alpha = b.iand_imm(b.tlb_color(1, 0), 255);
            return b.xr10(word, Some(alpha));
        }
        if xr1p {
            return b.xr10_one_plane(b.tlb_color(0, 0), true);
        }
        if xr {
            return b.xr10(b.tlb_color(0, 0), None);
        }
        let [r, g, blue, a] = [0, 1, 2, 3].map(|i| b.tlb_color(0, i));
        if f16 && !raw {
            b.vec4(b.fsat(r), b.fsat(g), b.fsat(blue), b.fsat(a))
        } else {
            b.vec4(r, g, blue, a)
        }
    }

    // Tiled subrectangle. Match the 1/512 texel shift of the AIR sampler in mfcs.c.
    pub(crate) fn blur_sample(self, uv: Def<'a>) -> Def<'a> {
        let b = self;
        let scale = b.param(2, b.offsets().tex);
        let crop = b.param(4, b.offsets().blur_crop);
        let xy = b.fsub(b.fmul(uv, scale), b.channels(crop, 3));
        let xy = b.fmul(b.fadd_imm(xy, 1.0 / 512.0), b.channels(crop, 12));
        b.texture_txl(xy)
    }

    // RGBA32F summed-area table. Width and height exclude the extra row and column.
    pub(crate) fn vblur_box(self, u: Def<'a>, v: Def<'a>, radius: Def<'a>) -> Def<'a> {
        let b = self;
        let pf = b.param(4, b.offsets().tex);
        let pi = b.param(4, b.offsets().tex + 16);
        let w = b.channel(pi, 0);
        let h = b.channel(pi, 1);
        let pitch = b.channel(pi, 2);
        let x = b.fmul(u, b.channel(pf, 0));
        let y = b.fmul(v, b.channel(pf, 1));
        let r = b.bcsel(
            b.flt_imm(radius, 2.0),
            b.fadd_imm(b.fmul_imm(radius, 0.5), 1.0),
            radius,
        );
        let half = b.bcsel(
            b.fge(b.imm_float(1.0), r),
            b.imm_float(0.5),
            b.fmul_imm(r, 1.5),
        );
        let bounds = |pos| {
            let lo = b.f2i32(b.ffloor(b.fadd_imm(b.fsub(pos, half), 0.5)));
            let hi = b.imax(lo, b.f2i32(b.ffloor(b.fadd_imm(b.fadd(pos, half), -0.5))));
            [lo, hi]
        };
        let xs = bounds(x);
        let ys = bounds(y);
        let xmax = b.iadd_imm(w, -1);
        let ymax = b.iadd_imm(h, -1);
        let zero = b.imm_int(0);
        let [x0, x1] = xs.map(|i| b.imin(b.imax(i, zero), xmax));
        let [y0, y1] = ys.map(|i| b.imin(b.imax(i, zero), ymax));
        let row0 = b.imul(y0, pitch);
        let row1 = b.imul(b.iadd_imm(y1, 1), pitch);
        let col0 = b.ishl_imm(x0, 4);
        let col1 = b.ishl_imm(b.iadd_imm(x1, 1), 4);
        let read = |row, col| b.texture_load(0, 4, b.iadd(row, col));
        let top_left = read(row0, col0);
        let top_right = read(row0, col1);
        let bottom_left = read(row1, col0);
        let bottom_right = read(row1, col1);
        let count = b.imul(b.iadd_imm(b.isub(x1, x0), 1), b.iadd_imm(b.isub(y1, y0), 1));
        let sum = b.fadd(
            b.fsub(b.fsub(bottom_right, top_right), bottom_left),
            top_left,
        );
        b.fdiv(sum, b.i2f32(count))
    }
}

impl<'a> Texture<'a> {
    pub(crate) fn level(self, width: Def<'a>, height: Def<'a>, pitch: Def<'a>) -> Level<'a> {
        Level {
            texture: self,
            width,
            height,
            pitch,
            base: None,
        }
    }

    fn load(self, count: u32, offset: Def<'a>) -> Def<'a> {
        self.builder.texture_load(self.slot, count, offset)
    }

    fn read_bytes(self, offset: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let word = self.load(1, b.iand_imm(offset, !3));
        b.ushr(word, b.ishl_imm(b.iand_imm(offset, 3), 3))
    }

    fn second_plane(self) -> (Def<'a>, Def<'a>) {
        let b = self.builder;
        let base = b.param(1, b.offsets().alpha_off + self.slot * 4);
        let pitch = b.param(1, b.offsets().alpha_pitch + self.slot * 4);
        (base, pitch)
    }

    pub(crate) fn sample(self, uv: Def<'a>, linear: bool, ycc_texels: bool, next: bool) -> Def<'a> {
        let b = self.builder;
        let offsets = b.offsets();
        let pf = b.param(4, offsets.tex + self.slot * 32);
        let pi = b.param(4, offsets.tex + self.slot * 32 + 16);
        let level = self.level(b.channel(pi, 0), b.channel(pi, 1), b.channel(pi, 2));
        let s = b.fmul(b.channel(uv, 0), b.channel(pf, 0));
        let t = b.fmul(b.channel(uv, 1), b.channel(pf, 1));
        if !linear {
            return level.fetch_at(b.f2i32(b.ffloor(s)), b.f2i32(b.ffloor(t)));
        }
        let s = b.fadd_imm(s, -0.5);
        let t = b.fadd_imm(t, -0.5);
        if matches!(self.format, YCC_2P | X420) && !ycc_texels {
            return self.sample_ycc2p(s, t, pf, pi);
        }
        let current = level.bilinear(s, t, false);
        if !next {
            return current;
        }
        // The normalized coordinates apply to both mip levels.
        let params = b.param(4, offsets.next + self.slot * 16);
        let mix = b.param(1, offsets.next_mix + self.slot * 4);
        let width = b.channel(params, 0);
        let height = b.channel(params, 1);
        let ns = b.fadd_imm(b.fmul(b.channel(uv, 0), b.i2f32(width)), -0.5);
        let nt = b.fadd_imm(b.fmul(b.channel(uv, 1), b.i2f32(height)), -0.5);
        let smaller = Level {
            texture: self,
            width,
            height,
            base: Some(b.channel(params, 3)),
            pitch: b.channel(params, 2),
        };
        b.flrp(current, smaller.bilinear(ns, nt, false), mix)
    }
}

impl<'a> Level<'a> {
    fn fetch_at(self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let texture = self.texture;
        let b = texture.builder;
        let clamp = |i, size| b.imin(b.imax(i, b.imm_int(0)), b.iadd_imm(size, -1));
        let x = clamp(x, self.width);
        let y = clamp(y, self.height);
        let mut row = b.imul(y, self.pitch);
        if let Some(base) = self.base {
            row = b.iadd(row, base);
        }
        let word = || texture.load(1, b.iadd(row, b.ishl_imm(x, 2)));
        match texture.format {
            YCC_2P | X420 => texture.fetch_ycc2p(x, y, row),
            YCC422 | YCC422_YF => texture.fetch_ycc(x, row, self.width),
            BGRA8 | RGBA8 => {
                let c = b.unpack_unorm_4x8(word());
                if texture.format == RGBA8 {
                    c
                } else {
                    b.vec4(
                        b.channel(c, 2),
                        b.channel(c, 1),
                        b.channel(c, 0),
                        b.channel(c, 3),
                    )
                }
            }
            BGR10A2 => {
                let w = word();
                let [r, g, blue] = [20, 10, 0].map(|shift| {
                    b.fmul_imm(
                        b.u2f32(b.iand_imm(b.ushr_imm(w, shift), 1023)),
                        1.0 / 1023.0,
                    )
                });
                b.vec4(
                    r,
                    g,
                    blue,
                    b.fmul_imm(b.u2f32(b.ushr_imm(w, 30)), 1.0 / 3.0),
                )
            }
            XR10 => b.xr10(word(), None),
            XR10_1P => b.xr10_one_plane(word(), false),
            XR10_2P => {
                let w = word();
                let (base, pitch) = texture.second_plane();
                let offset = b.iadd(b.iadd(base, b.imul(y, pitch)), x);
                let alpha = b.iand_imm(texture.read_bytes(offset), 255);
                b.xr10(w, Some(alpha))
            }
            RGBA16U => {
                let offset = b.iadd(row, b.ishl_imm(x, 3));
                let lo = texture.load(1, offset);
                let hi = texture.load(1, b.iadd_imm(offset, 4));
                let high_byte = |w, shift| b.unorm8(b.byte(w, shift));
                b.vec4(
                    high_byte(lo, 8),
                    high_byte(lo, 24),
                    high_byte(hi, 8),
                    high_byte(hi, 24),
                )
            }
            RGBA16F | RGBA16F_RAW => {
                let offset = b.iadd(row, b.ishl_imm(x, 3));
                let lo = b.unpack_half_2x16(texture.load(1, offset));
                let hi = b.unpack_half_2x16(texture.load(1, b.iadd_imm(offset, 4)));
                // WindowServer already gamma-encodes extended sRGB in these surfaces.
                let channel = |w, i| {
                    let v = b.channel(w, i);
                    if texture.format == RGBA16F_RAW {
                        v
                    } else {
                        b.fsat(v)
                    }
                };
                b.vec4(
                    channel(lo, 0),
                    channel(lo, 1),
                    channel(hi, 0),
                    channel(hi, 1),
                )
            }
            _ => {
                // R8 and RG8 replicate red. The second byte, when present, supplies alpha.
                let rg = texture.format == RG8;
                let offset = b.iadd(row, if rg { b.ishl_imm(x, 1) } else { x });
                let bits = texture.read_bytes(offset);
                let v = b.unorm8(b.iand_imm(bits, 255));
                let a = if rg { b.unorm8(b.byte(bits, 8)) } else { v };
                b.vec4(v, v, v, a)
            }
        }
    }

    pub(crate) fn fetch(self, x: Def<'a>, y: Def<'a>, zero_outside: bool) -> Def<'a> {
        if !zero_outside {
            return self.fetch_at(x, y);
        }
        let b = self.texture.builder;
        let outside = |i, size| b.ior(b.ilt_imm(i, 0), b.ige(i, size));
        let out = b.ior(outside(x, self.width), outside(y, self.height));
        b.bcsel(out, b.transparent(), self.fetch_at(x, y))
    }

    pub(crate) fn cs_bilinear(self, s: Def<'a>, t: Def<'a>) -> Def<'a> {
        let b = self.texture.builder;
        self.bilinear(b.fadd_imm(s, -0.5), b.fadd_imm(t, -0.5), true)
    }

    fn bilinear(self, s: Def<'a>, t: Def<'a>, zero_outside: bool) -> Def<'a> {
        let b = self.texture.builder;
        let fs = b.ffloor(s);
        let ft = b.ffloor(t);
        let fx = b.fsub(s, fs);
        let fy = b.fsub(t, ft);
        let x0 = b.f2i32(fs);
        let y0 = b.f2i32(ft);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let c00 = self.fetch(x0, y0, zero_outside);
        let c10 = self.fetch(x1, y0, zero_outside);
        let c01 = self.fetch(x0, y1, zero_outside);
        let c11 = self.fetch(x1, y1, zero_outside);
        b.flrp(b.flrp(c00, c10, fx), b.flrp(c01, c11, fx), fy)
    }
}
