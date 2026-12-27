//! Reconstruct chroma at the center of each luma texel, then filter the
//! saturated RGB texels. This order matches the ycc_oracle and ycc2p_oracle
//! results for Apple GPUs recorded with mfws.c.

use super::{Builder, Def, Texture, X420, YCC422};

struct Axis<'a> {
    luma: Def<'a>,
    fraction: Def<'a>,
    chroma: Def<'a>,
    // For each luma texel, the contributions of chroma steps 0→1 and 1→2.
    weights: [[Def<'a>; 2]; 2],
}

impl<'a> Builder<'a> {
    fn ycc_axis(self, pos: Def<'a>, size: Def<'a>, ratio: Def<'a>, max: Def<'a>) -> Axis<'a> {
        let b = self;
        let zero = b.imm_float(0.0);
        let pos = b.fmin(b.fmax(pos, zero), b.fadd_imm(size, -1.0));
        let first = b.fmin(b.ffloor(pos), b.fadd_imm(size, -2.0));
        let fraction = b.fsub(pos, first);
        let luma = b.f2i32(first);
        let a = b.fadd_imm(b.fmul(b.fadd_imm(first, 0.5), ratio), -0.5);
        let centers = [a, b.fadd(a, ratio)];
        let start = b.fmax(b.fmin(b.ffloor(a), b.fadd_imm(max, -2.0)), zero);
        let chroma = b.f2i32(start);
        let weights = centers.map(|p| {
            let q = b.fsub(b.fmin(b.fmax(p, zero), max), start);
            [
                b.fmin(q, b.imm_float(1.0)),
                b.fmax(b.fadd_imm(q, -1.0), zero),
            ]
        });
        Axis {
            luma,
            fraction,
            chroma,
            weights,
        }
    }

    fn lerp3(self, [a, mid, c]: [Def<'a>; 3], [u, v]: [Def<'a>; 2]) -> Def<'a> {
        let b = self;
        b.fadd(
            b.fadd(a, b.fmul(b.fsub(mid, a), u)),
            b.fmul(b.fsub(c, mid), v),
        )
    }

    fn chroma10(self, word: Def<'a>) -> Def<'a> {
        self.vec2(
            self.u2f32(self.iand_imm(self.ushr_imm(word, 6), 1023)),
            self.u2f32(self.ushr_imm(word, 22)),
        )
    }
}

impl<'a> Texture<'a> {
    fn matrix_row(self, i: u32) -> Def<'a> {
        self.builder
            .param(4, self.builder.offsets().ycc + self.slot * 48 + i * 16)
    }

    fn ycc_rgb(self, luma: Def<'a>, cb: Def<'a>, cr: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let ycc = b.vec4(luma, cb, cr, b.imm_float(1.0));
        let [r, g, blue] = [0, 1, 2].map(|i| b.fsat(b.fdot4(self.matrix_row(i), ycc)));
        b.vec4(r, g, blue, b.imm_float(1.0))
    }

    pub(super) fn fetch_ycc(self, x: Def<'a>, row: Def<'a>, width: Def<'a>) -> Def<'a> {
        // For 4:2:2, even columns take 1/4 chroma from the pair to the left,
        // odd columns from the right. The current pair contributes the other 3/4.
        let b = self.builder;
        let (luma_shift, cb_shift) = if self.format == YCC422 {
            (8, 0)
        } else {
            (0, 8)
        };
        let pair = b.ushr_imm(x, 1);
        let odd = b.iand_imm(x, 1);
        let last = b.iadd_imm(b.ushr_imm(b.iadd_imm(width, 1), 1), -1);
        let adjacent = b.bcsel(b.ine_imm(odd, 0), b.iadd_imm(pair, 1), b.iadd_imm(pair, -1));
        let neighbor = b.imin(b.imax(adjacent, b.imm_int(0)), last);
        let load = |index| self.load(1, b.iadd(row, b.ishl_imm(index, 2)));
        let word = load(pair);
        let other = load(neighbor);
        let shift = b.iadd_imm(b.ishl_imm(odd, 4), luma_shift);
        let luma = b.unorm8(b.iand_imm(b.ushr(word, shift), 255));
        let [cb, cr] = [cb_shift, cb_shift + 16].map(|shift| b.u2f32(b.byte(word, shift)));
        let [cbn, crn] = [cb_shift, cb_shift + 16].map(|shift| b.u2f32(b.byte(other, shift)));
        let mix = |a, c| b.fmul_imm(b.flrp(a, c, b.imm_float(0.25)), 1.0 / 255.0);
        self.ycc_rgb(luma, mix(cb, cbn), mix(cr, crn))
    }

    // X420 video-range codes are exactly four times those consumed by the matrix.
    fn unit(self) -> f64 {
        if self.format == X420 {
            1.0 / 1020.0
        } else {
            1.0 / 255.0
        }
    }

    fn luma_code(self, word: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let code = if self.format == X420 {
            b.iand_imm(b.ushr_imm(word, 6), 1023)
        } else {
            b.iand_imm(word, 255)
        };
        b.u2f32(code)
    }

    fn chroma_offset(self, base: Def<'a>, pitch: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let shift = if self.format == X420 { 2 } else { 1 };
        b.iadd(b.iadd(base, b.imul(y, pitch)), b.ishl_imm(x, shift))
    }

    pub(super) fn fetch_ycc2p(self, x: Def<'a>, y: Def<'a>, row: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let ten = self.format == X420;
        let offset = b.iadd(row, if ten { b.ishl_imm(x, 1) } else { x });
        let luma = b.fmul_imm(self.luma_code(self.read_bytes(offset)), self.unit());
        let (base, pitch) = self.second_plane();
        let cp = b.param(4, b.offsets().ycc2p + self.slot * 16);
        let center = |coord, i| {
            b.fadd_imm(
                b.fmul(b.fadd_imm(b.u2f32(coord), 0.5), b.channel(cp, i)),
                -0.5,
            )
        };
        let cx = center(x, 0);
        let cy = center(y, 1);
        let floor_x = b.ffloor(cx);
        let floor_y = b.ffloor(cy);
        let fx = b.fsub(cx, floor_x);
        let fy = b.fsub(cy, floor_y);
        let xmax = b.f2i32(b.channel(cp, 2));
        let ymax = b.f2i32(b.channel(cp, 3));
        let x0 = b.f2i32(floor_x);
        let y0 = b.f2i32(floor_y);
        let zero = b.imm_int(0);
        let clamp = |i, max| b.imin(b.imax(i, zero), max);
        let xa = clamp(x0, xmax);
        let xb = clamp(b.iadd_imm(x0, 1), xmax);
        let ya = clamp(y0, ymax);
        let yb = clamp(b.iadd_imm(y0, 1), ymax);
        let chroma = |x, y| {
            let off = self.chroma_offset(base, pitch, x, y);
            if ten {
                b.chroma10(self.load(1, b.iand_imm(off, !3)))
            } else {
                let word = self.read_bytes(off);
                b.vec2(b.u2f32(b.iand_imm(word, 255)), b.u2f32(b.byte(word, 8)))
            }
        };
        let c00 = chroma(xa, ya);
        let c10 = chroma(xb, ya);
        let c01 = chroma(xa, yb);
        let c11 = chroma(xb, yb);
        let c = b.fmul_imm(
            b.flrp(b.flrp(c00, c10, fx), b.flrp(c01, c11, fx), fy),
            self.unit(),
        );
        self.ycc_rgb(luma, b.channel(c, 0), b.channel(c, 1))
    }

    fn luma_block(
        self,
        x: Def<'a>,
        y: Def<'a>,
        pitch: Def<'a>,
        last_pair: Def<'a>,
        scale: Def<'a>,
    ) -> [[Def<'a>; 2]; 2] {
        let b = self.builder;
        let ten = self.format == X420;
        let byte = if ten { b.ishl_imm(x, 1) } else { x };
        let start = b.imin(b.iand_imm(byte, !3), last_pair);
        let k0 = b.isub(byte, start);
        let k1 = b.iadd_imm(k0, if ten { 2 } else { 1 });
        let row = b.iadd(b.imul(y, pitch), start);
        [0, 1].map(|r| {
            let words = self.load(2, if r == 0 { row } else { b.iadd(row, pitch) });
            [k0, k1].map(|k| {
                let word = b.bcsel(b.ilt_imm(k, 4), b.channel(words, 0), b.channel(words, 1));
                let code = b.ushr(word, b.iand_imm(b.ishl_imm(k, 3), 31));
                b.fmul(self.luma_code(code), scale)
            })
        })
    }

    // Read three rows of three chroma samples and interpolate each row to
    // the two luma columns before doing the vertical interpolation.
    fn chroma_rows(
        self,
        base: Def<'a>,
        pitch: Def<'a>,
        x: &Axis<'a>,
        y: &Axis<'a>,
    ) -> [[Def<'a>; 2]; 3] {
        let b = self.builder;
        let ten = self.format == X420;
        let first = self.chroma_offset(base, pitch, x.chroma, y.chroma);
        let odd = (!ten).then(|| b.ine_imm(b.iand_imm(first, 2), 0));
        let mut offset = if ten { first } else { b.iand_imm(first, !3) };
        [0, 1, 2].map(|row| {
            let words = self.load(if ten { 3 } else { 2 }, offset);
            if row < 2 {
                offset = b.iadd(offset, pitch);
            }
            let samples = if let Some(odd) = odd {
                let w0 = b.channel(words, 0);
                let w1 = b.channel(words, 1);
                let lo0 = b.iand_imm(w0, 0xffff);
                let hi0 = b.ushr_imm(w0, 16);
                let lo1 = b.iand_imm(w1, 0xffff);
                let hi1 = b.ushr_imm(w1, 16);
                [
                    b.bcsel(odd, hi0, lo0),
                    b.bcsel(odd, lo1, hi0),
                    b.bcsel(odd, hi1, lo1),
                ]
                .map(|v| b.vec2(b.u2f32(b.iand_imm(v, 255)), b.u2f32(b.ushr_imm(v, 8))))
            } else {
                [0, 1, 2].map(|k| b.chroma10(b.channel(words, k)))
            };
            x.weights.map(|weights| b.lerp3(samples, weights))
        })
    }

    // For a plain matrix, neighboring luma texels share chroma reads.
    // Five vector loads cover two rows of luma and three rows of chroma.
    pub(super) fn sample_ycc2p(self, s: Def<'a>, t: Def<'a>, pf: Def<'a>, pi: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let cp = b.param(4, b.offsets().ycc2p + self.slot * 16);
        let (base, chroma_pitch) = self.second_plane();
        let pitch = b.channel(pi, 2);
        let last_pair = b.channel(pi, 3);
        let x = b.ycc_axis(s, b.channel(pf, 2), b.channel(cp, 0), b.channel(cp, 2));
        let y = b.ycc_axis(t, b.channel(pf, 3), b.channel(cp, 1), b.channel(cp, 3));
        let [mr, mg, mb] = [0, 1, 2].map(|i| self.matrix_row(i));
        let scale = |row, i| b.fmul_imm(b.channel(row, i), self.unit());
        let my = scale(mr, 0);
        let mrv = scale(mr, 2);
        let mgu = scale(mg, 1);
        let mgv = scale(mg, 2);
        let mbu = scale(mb, 1);
        let luma = self.luma_block(x.luma, y.luma, pitch, last_pair, my);
        let rows = self.chroma_rows(base, chroma_pitch, &x, &y);
        let lines = [0, 1].map(|r| {
            let pixels = [0, 1].map(|k| {
                let chroma = b.lerp3(rows.map(|row| row[k]), y.weights[r]);
                let cb = b.channel(chroma, 0);
                let cr = b.channel(chroma, 1);
                let red = b.fadd(b.fmul(cr, mrv), b.channel(mr, 3));
                let green = b.fadd(b.fadd(b.fmul(cb, mgu), b.channel(mg, 3)), b.fmul(cr, mgv));
                let blue = b.fadd(b.fmul(cb, mbu), b.channel(mb, 3));
                let [red, green, blue] = [red, green, blue].map(|c| b.fsat(b.fadd(c, luma[r][k])));
                b.vec3(red, green, blue)
            });
            b.flrp(pixels[0], pixels[1], x.fraction)
        });
        let rgb = b.flrp(lines[0], lines[1], y.fraction);
        b.vec4(
            b.channel(rgb, 0),
            b.channel(rgb, 1),
            b.channel(rgb, 2),
            b.imm_float(1.0),
        )
    }
}
