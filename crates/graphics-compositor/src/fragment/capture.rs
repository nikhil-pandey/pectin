//! Clamped copies, backdrop capture, narrow blur and downsampling.
#![forbid(unsafe_code)]

use super::{Builder, Def, Fragment};
use crate::color_nir::VariableKind;
use crate::texture::Level;

impl<'a> Builder<'a> {
    pub(super) fn base_level(self, format: i32) -> Level<'a> {
        let info = self.param(4, self.offsets().tex + 16);
        let [width, height, pitch] = [0, 1, 2].map(|i| self.channel(info, i));
        self.texture(0, format).level(width, height, pitch)
    }

    fn mirror(self, x: Def<'a>, min: Def<'a>, max: Def<'a>) -> Def<'a> {
        let b = self;
        let x = b.bcsel(b.ilt(x, min), b.isub(b.ishl_imm(min, 1), x), x);
        b.bcsel(b.ilt(max, x), b.isub(b.ishl_imm(max, 1), x), x)
    }

    fn integer_rect(self, rect: Def<'a>) -> [Def<'a>; 4] {
        [0, 1, 2, 3].map(|i| self.f2i32(self.channel(rect, i)))
    }

    fn narrow_blur(self, level: Level<'a>, x: Def<'a>, y: Def<'a>, count: Def<'a>) -> Def<'a> {
        let b = self;
        // One loop over pairs, with the negative offset first.
        let sum = b.sum_taps(
            c"nb_k",
            c"nb_acc",
            |k| b.ige(k, count),
            |k, sum| {
                let pair = b.ushr_imm(k, 1);
                let positive = b.ine_imm(b.iand_imm(k, 1), 0);
                let offset = b.tap_offset(pair);
                let weight = b.tap_weight(pair);
                let dx = b.channel(offset, 0);
                let dy = b.channel(offset, 1);
                let sx = b.bcsel(positive, b.fadd(x, dx), b.fsub(x, dx));
                let sy = b.bcsel(positive, b.fadd(y, dy), b.fsub(y, dy));
                let sample = level.cs_bilinear(sx, sy);
                b.fadd(b.load(sum), b.fmul(sample, weight))
            },
        );
        b.load(sum)
    }

    // Odd windows read n x n texels with zero outside the texture. Even
    // windows use (n/2) x (n/2) bilinear taps, each covering a 2 x 2 block.
    fn downsample(
        self,
        level: Level<'a>,
        x: Def<'a>,
        y: Def<'a>,
        count: Def<'a>,
        even: bool,
    ) -> Def<'a> {
        let b = self;
        let half = b.imm_float(0.5);
        let n = b.i2f32(count);
        let offset = b.fsub(half, if even { n } else { b.fmul_imm(n, 0.5) });
        let origin = |center| {
            let start = b.ffloor(b.fadd(center, offset));
            if even { start } else { b.f2i32(start) }
        };
        let x0 = origin(x);
        let y0 = origin(y);
        let row = b.variable(VariableKind::Index, 0, if even { c"de_j" } else { c"do_j" });
        let col = b.variable(VariableKind::Index, 0, if even { c"de_i" } else { c"do_i" });
        let sum = b.variable(
            VariableKind::Sum,
            0,
            if even { c"de_acc" } else { c"do_acc" },
        );
        b.store(row, b.imm_int(0));
        b.store(sum, b.transparent());
        let done = |k| b.ige(k, count);
        let center = |start, i| b.fadd(start, b.i2f32(b.iadd_imm(b.ishl_imm(i, 1), 1)));
        b.index_loop(row, done, |j| {
            let sy = if even { center(y0, j) } else { j };
            b.store(col, b.imm_int(0));
            b.index_loop(col, done, |i| {
                let sample = if even {
                    level.cs_bilinear(center(x0, i), sy)
                } else {
                    level.fetch(b.iadd(x0, i), b.iadd(y0, j), true)
                };
                b.store(sum, b.fadd(b.load(sum), sample));
            });
        });
        b.load(sum)
    }
}

impl<'a> Fragment<'a> {
    pub(super) fn copy_clamp(&self) -> Def<'a> {
        let b = self.builder;
        let mode = self.extra() & 7;
        let level = b.base_level(self.format(0));
        let rect = b.param(4, b.offsets().copy_rc);
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        let pixel = |pos| b.f2i32(b.ffloor(pos));
        let clamp = |pos, i| b.fmin(b.fmax(pos, b.channel(rect, i)), b.channel(rect, i + 2));
        if mode == 5 {
            // A full-texture rectangle already gets the right clamp from fetch.
            return level.fetch(pixel(u), pixel(v), false);
        }
        if mode == 4 {
            return level.cs_bilinear(clamp(u, 0), clamp(v, 1));
        }
        let mut miss = b.imm_bool(false);
        let (mut x, mut y) = if mode == 3 {
            let u = clamp(u, 0);
            let v = clamp(v, 1);
            (pixel(u), pixel(v))
        } else {
            (pixel(u), pixel(v))
        };
        if mode != 3 {
            let [x0, y0, x1, y1] = b.integer_rect(rect);
            if mode == 0 {
                miss = b.ior(
                    b.ior(b.ilt(x, x0), b.ilt(x1, x)),
                    b.ior(b.ilt(y, y0), b.ilt(y1, y)),
                );
            } else {
                if mode == 2 {
                    let inside = b.iand(
                        b.iand(b.ige(x, x0), b.ige(x1, x)),
                        b.iand(b.ige(y, y0), b.ige(y1, y)),
                    );
                    let mx = b.mirror(x, x0, x1);
                    let my = b.mirror(y, y0, y1);
                    x = b.bcsel(inside, x, mx);
                    y = b.bcsel(inside, y, my);
                }
                x = b.imin(b.imax(x, x0), x1);
                y = b.imin(b.imax(y, y0), y1);
            }
        }
        let color = level.fetch(x, y, true);
        b.bcsel(miss, b.transparent(), color)
    }

    pub(super) fn capture(&self) -> Def<'a> {
        let b = self.builder;
        let mode = self.extra() & 3;
        let level = b.base_level(self.format(0));
        let u = b.channel(self.uv[0], 0);
        let v = b.channel(self.uv[0], 1);
        if mode == 0 {
            return level.cs_bilinear(u, v);
        }
        let count = b.param(1, b.offsets().cs_n);
        let sum = b.sum_taps(
            c"cap_k",
            c"cap_acc",
            |k| b.ige(k, count),
            |k, sum| {
                if mode == 1 {
                    let offset = b.tap_offset(k);
                    let weight = b.tap_weight(k);
                    let sample = level.cs_bilinear(
                        b.fadd(u, b.channel(offset, 0)),
                        b.fadd(v, b.channel(offset, 1)),
                    );
                    b.fadd(b.load(sum), b.fmul(sample, weight))
                } else {
                    // Sixteen taps from the four offsets reflected in each quadrant.
                    let index = b.iand_imm(k, 3);
                    let qx = b.iand_imm(b.ushr_imm(k, 2), 1);
                    let qy = b.iand_imm(b.ushr_imm(k, 3), 1);
                    let offset = b.tap_offset(index);
                    let dx = b.channel(offset, 0);
                    let dy = b.channel(offset, 1);
                    let sx = b.bcsel(b.ine_imm(qx, 0), b.fsub(u, dx), b.fadd(u, dx));
                    let sy = b.bcsel(b.ine_imm(qy, 0), b.fsub(v, dy), b.fadd(v, dy));
                    let sample = level.cs_bilinear(sx, sy);
                    b.fadd(b.load(sum), sample)
                }
            },
        );
        let color = b.load(sum);
        if mode == 1 {
            color
        } else {
            b.fmul_imm(color, 0.0625)
        }
    }

    pub(super) fn compute_blur(&self) -> Def<'a> {
        let b = self.builder;
        let mode = self.extra() & 3;
        let level = b.base_level(self.format(0));
        let rect = b.param(4, b.offsets().copy_rc);
        let params = b.param(4, b.offsets().blur_edr);
        let edr = b.channel(params, 0);
        let outside = b.ine_imm(b.channel(params, 1), 0);
        let count = b.channel(params, 2);
        let inverse_area = b.channel(params, 3);
        let x = b.channel(self.uv[0], 0);
        let y = b.channel(self.uv[0], 1);
        let [px, py] = [0, 1].map(|i| b.f2i32(b.ffloor(b.channel(self.uv[1], i))));
        let [x0, y0, x1, y1] = b.integer_rect(rect);
        let inside = b.iand(
            b.iand(b.ige(px, x0), b.ilt(px, x1)),
            b.iand(b.ige(py, y0), b.ilt(py, y1)),
        );
        let copy = || level.cs_bilinear(x, y);
        let zero = || b.transparent();
        if mode == 0 {
            return b.if_else(b.ior(inside, outside), copy, zero);
        }
        b.if_else(
            inside,
            || {
                if mode == 1 {
                    let sum = b.narrow_blur(level, x, y, count);
                    self.finish_blur(sum, self.extra() & 4 != 0, Some(edr))
                } else {
                    b.fmul(b.downsample(level, x, y, count, mode == 3), inverse_area)
                }
            },
            || b.if_else(outside, copy, zero),
        )
    }
}
