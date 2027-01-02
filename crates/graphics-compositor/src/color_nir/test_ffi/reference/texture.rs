//! Texture decoding, filtering and tile-buffer reads from mfws.c at 2bcf1b8.
use super::{Def, Reference, values::*};

impl<'a> Reference<'a> {
    // The 8-bit approximation of an XR channel is (code - 384) / 2.
    fn xr10_u8(&self, w: Def<'a>, sh: u32) -> Def<'a> {
        let b = self.b;
        let c = b.iand_imm(b.ushr_imm(w, sh), 0x3ff);
        let v = b.ushr_imm(b.imax(b.iadd_imm(c, -384), b.imm_int(0)), 1);
        b.umin(v, b.imm_int(255))
    }

    fn xr10_decode(&self, w: Def<'a>) -> Def<'a> {
        let b = self.b;
        let k = 1.0 / 255.0;
        b.vec4(
            b.fmul_imm(b.u2f32(self.xr10_u8(w, 20)), k),
            b.fmul_imm(b.u2f32(self.xr10_u8(w, 10)), k),
            b.fmul_imm(b.u2f32(self.xr10_u8(w, 0)), k),
            b.imm_float(1.0),
        )
    }

    fn fetch_ycc(&self, t: u32, fmt: u32, x: Def<'a>, row: Def<'a>, w: Def<'a>) -> Def<'a> {
        let b = self.b;
        let y_lo = if fmt == FMT_YCC422 { 1 } else { 0 };
        let cb_byte = if fmt == FMT_YCC422 { 0 } else { 1 };
        let k = b.ushr_imm(x, 1);
        let odd = b.iand_imm(x, 1);
        let cw1 = b.iadd_imm(b.ushr_imm(b.iadd_imm(w, 1), 1), -1);
        let kn = b.imin(
            b.imax(
                b.bcsel(b.ine_imm(odd, 0), b.iadd_imm(k, 1), b.iadd_imm(k, -1)),
                b.imm_int(0),
            ),
            cw1,
        );
        let word = b.texture_load(t, 1, b.iadd(row, b.ishl_imm(k, 2)));
        let wn = b.texture_load(t, 1, b.iadd(row, b.ishl_imm(kn, 2)));
        let ysh = b.iadd_imm(b.ishl_imm(odd, 4), y_lo * 8);
        let k8 = 1.0 / 255.0;
        let luma = b.fmul_imm(b.u2f32(b.iand_imm(b.ushr(word, ysh), 0xff)), k8);
        let mut cb = b.u2f32(b.iand_imm(b.ushr_imm(word, cb_byte * 8), 0xff));
        let mut cr = b.u2f32(b.iand_imm(b.ushr_imm(word, (cb_byte + 2) * 8), 0xff));
        let cbn = b.u2f32(b.iand_imm(b.ushr_imm(wn, cb_byte * 8), 0xff));
        let crn = b.u2f32(b.iand_imm(b.ushr_imm(wn, (cb_byte + 2) * 8), 0xff));
        cb = b.fmul_imm(b.flrp(cb, cbn, b.imm_float(0.25)), k8);
        cr = b.fmul_imm(b.flrp(cr, crn, b.imm_float(0.25)), k8);
        let v = b.vec4(luma, cb, cr, b.imm_float(1.0));
        let mut rgb = [x; 3];
        for r in 0..3 {
            let m = b.param(4, OFFSET_YCC + ((t * 48) + (r * 16)));
            rgb[r as usize] = b.fsat(b.fdot4(m, v));
        }
        b.vec4(rgb[0], rgb[1], rgb[2], b.imm_float(1.0))
    }

    fn ycc2p_chroma(
        &self,
        t: u32,
        ten: bool,
        aoff: Def<'a>,
        apitch: Def<'a>,
        cx: Def<'a>,
        cy: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let off = b.iadd(
            b.iadd(aoff, b.imul(cy, apitch)),
            b.ishl_imm(cx, if ten { 2 } else { 1 }),
        );
        let w = b.texture_load(t, 1, b.iand_imm(off, !3));
        if ten {
            return b.vec2(
                b.u2f32(b.iand_imm(b.ushr_imm(w, 6), 1023)),
                b.u2f32(b.ushr_imm(w, 22)),
            );
        }
        let v = b.ushr(w, b.ishl_imm(b.iand_imm(off, 3), 3));
        b.vec2(
            b.u2f32(b.iand_imm(v, 0xff)),
            b.u2f32(b.iand_imm(b.ushr_imm(v, 8), 0xff)),
        )
    }

    fn fetch_ycc2p(&self, t: u32, ten: bool, x: Def<'a>, y: Def<'a>, row: Def<'a>) -> Def<'a> {
        let b = self.b;
        let unit = 1.0 / (if ten { 1020.0 } else { 255.0 });
        let loff = b.iadd(row, if ten { b.ishl_imm(x, 1) } else { x });
        let lw = b.texture_load(t, 1, b.iand_imm(loff, !3));
        let word = b.ushr(lw, b.ishl_imm(b.iand_imm(loff, 3), 3));
        let code = if ten {
            b.iand_imm(b.ushr_imm(word, 6), 1023)
        } else {
            b.iand_imm(word, 255)
        };
        let luma = b.fmul_imm(b.u2f32(code), unit);
        let aoff = b.param(1, OFFSET_ALPHA_OFF + (t * 4));
        let apitch = b.param(1, OFFSET_ALPHA_PITCH + (t * 4));
        let cp = b.param(4, OFFSET_YCC2P + (t * 16));
        let cx = b.fadd_imm(b.fmul(b.fadd_imm(b.u2f32(x), 0.5), b.channel(cp, 0)), -0.5);
        let cy = b.fadd_imm(b.fmul(b.fadd_imm(b.u2f32(y), 0.5), b.channel(cp, 1)), -0.5);
        let fx0 = b.ffloor(cx);
        let fy0 = b.ffloor(cy);
        let fx = b.fsub(cx, fx0);
        let fy = b.fsub(cy, fy0);
        let cmx = b.f2i32(b.channel(cp, 2));
        let cmy = b.f2i32(b.channel(cp, 3));
        let x0 = b.f2i32(fx0);
        let y0 = b.f2i32(fy0);
        let zero = b.imm_int(0);
        let xa = b.imin(b.imax(x0, zero), cmx);
        let xb = b.imin(b.imax(b.iadd_imm(x0, 1), zero), cmx);
        let ya = b.imin(b.imax(y0, zero), cmy);
        let yb = b.imin(b.imax(b.iadd_imm(y0, 1), zero), cmy);
        let c00 = self.ycc2p_chroma(t, ten, aoff, apitch, xa, ya);
        let c10 = self.ycc2p_chroma(t, ten, aoff, apitch, xb, ya);
        let c01 = self.ycc2p_chroma(t, ten, aoff, apitch, xa, yb);
        let c11 = self.ycc2p_chroma(t, ten, aoff, apitch, xb, yb);
        let c = b.fmul_imm(b.flrp(b.flrp(c00, c10, fx), b.flrp(c01, c11, fx), fy), unit);
        let v = b.vec4(luma, b.channel(c, 0), b.channel(c, 1), b.imm_float(1.0));
        let mut rgb = [x; 3];
        for r in 0..3 {
            let m = b.param(4, OFFSET_YCC + ((t * 48) + (r * 16)));
            rgb[r as usize] = b.fsat(b.fdot4(m, v));
        }
        b.vec4(rgb[0], rgb[1], rgb[2], b.imm_float(1.0))
    }

    fn lerp3(&self, c: [Def<'a>; 3], u: Def<'a>, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        b.fadd(
            b.fadd(c[0], b.fmul(b.fsub(c[1], c[0]), u)),
            b.fmul(b.fsub(c[2], c[1]), v),
        )
    }

    // Return the first luma texel, its interpolation weight, the first chroma
    // sample and the two pairs of chroma interpolation weights.
    fn ycc2p_axis(
        &self,
        mut s: Def<'a>,
        size: Def<'a>,
        ratio: Def<'a>,
        cmax: Def<'a>,
    ) -> (Def<'a>, Def<'a>, Def<'a>, [Def<'a>; 2], [Def<'a>; 2]) {
        let b = self.b;
        let zero = b.imm_float(0.0);
        s = b.fmin(b.fmax(s, zero), b.fadd_imm(size, -1.0));
        let f0 = b.fmin(b.ffloor(s), b.fadd_imm(size, -2.0));
        let w = b.fsub(s, f0);
        let l0 = b.f2i32(f0);
        let pa = b.fadd_imm(b.fmul(b.fadd_imm(f0, 0.5), ratio), -0.5);
        let p = [pa, b.fadd(pa, ratio)];
        let cf = b.fmax(b.fmin(b.ffloor(pa), b.fadd_imm(cmax, -2.0)), zero);
        let c0 = b.f2i32(cf);
        let mut u = [zero; 2];
        let mut v = [zero; 2];
        for k in 0..2 {
            let q = b.fsub(b.fmin(b.fmax(p[k as usize], zero), cmax), cf);
            u[k as usize] = b.fmin(q, b.imm_float(1.0));
            v[k as usize] = b.fmax(b.fadd_imm(q, -1.0), zero);
        }
        (l0, w, c0, u, v)
    }

    // Four decoded RGB texels share a 2×2 luma window and 3×3 chroma window.
    // Saturate each result before the final bilinear interpolation.
    fn sample_ycc2p(
        &self,
        t: u32,
        ten: bool,
        s: Def<'a>,
        tt: Def<'a>,
        pf: Def<'a>,
        pi: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let cp = b.param(4, OFFSET_YCC2P + (t * 16));
        let aoff = b.param(1, OFFSET_ALPHA_OFF + (t * 4));
        let apitch = b.param(1, OFFSET_ALPHA_PITCH + (t * 4));
        let pitch = b.channel(pi, 2);
        let last2 = b.channel(pi, 3);
        let (lx, fx, cx, ux, vx) =
            self.ycc2p_axis(s, b.channel(pf, 2), b.channel(cp, 0), b.channel(cp, 2));
        let (ly, fy, cy, uy, vy) =
            self.ycc2p_axis(tt, b.channel(pf, 3), b.channel(cp, 1), b.channel(cp, 3));
        let mut m = [s; 3];
        for r in 0..3 {
            m[r as usize] = b.param(4, OFFSET_YCC + ((t * 48) + (r * 16)));
        }
        let unit = 1.0 / (if ten { 1020.0 } else { 255.0 });
        let my = b.fmul_imm(b.channel(m[0], 0), unit);
        let mrv = b.fmul_imm(b.channel(m[0], 2), unit);
        let mgu = b.fmul_imm(b.channel(m[1], 1), unit);
        let mgv = b.fmul_imm(b.channel(m[1], 2), unit);
        let mbu = b.fmul_imm(b.channel(m[2], 1), unit);
        let mut luma = [[s; 2]; 2];
        let lb = if ten { b.ishl_imm(lx, 1) } else { lx };
        let lw = b.imin(b.iand_imm(lb, !3), last2);
        let k0 = b.isub(lb, lw);
        let k1 = b.iadd_imm(k0, if ten { 2 } else { 1 });
        let row = b.iadd(b.imul(ly, pitch), lw);
        for r in 0..2 {
            let w = b.texture_load(t, 2, if r != 0 { b.iadd(row, pitch) } else { row });
            for c in 0..2 {
                let k = if c != 0 { k1 } else { k0 };
                let mut x = b.bcsel(b.ilt_imm(k, 4), b.channel(w, 0), b.channel(w, 1));
                x = b.ushr(x, b.iand_imm(b.ishl_imm(k, 3), 31));
                x = if ten {
                    b.iand_imm(b.ushr_imm(x, 6), 1023)
                } else {
                    b.iand_imm(x, 255)
                };
                luma[r as usize][c as usize] = b.fmul(b.u2f32(x), my);
            }
        }
        let mut h = [[s; 3]; 2];
        let cb = b.iadd(
            b.iadd(aoff, b.imul(cy, apitch)),
            b.ishl_imm(cx, if ten { 2 } else { 1 }),
        );
        let odd = (!ten).then(|| b.ine_imm(b.iand_imm(cb, 2), 0));
        let mut cw = if ten { cb } else { b.iand_imm(cb, !3) };
        for r in 0..3 {
            let mut c = [s; 3];
            let w = b.texture_load(t, if ten { 3 } else { 2 }, cw);
            if r < 2 {
                cw = b.iadd(cw, apitch);
            }
            if ten {
                for k in 0..3 {
                    let x = b.channel(w, k);
                    c[k as usize] = b.vec2(
                        b.u2f32(b.iand_imm(b.ushr_imm(x, 6), 1023)),
                        b.u2f32(b.ushr_imm(x, 22)),
                    );
                }
            } else {
                let w0 = b.channel(w, 0);
                let w1 = b.channel(w, 1);
                let lo0 = b.iand_imm(w0, 0xffff);
                let hi0 = b.ushr_imm(w0, 16);
                let lo1 = b.iand_imm(w1, 0xffff);
                let hi1 = b.ushr_imm(w1, 16);
                let odd = odd.expect("8-bit chroma alignment");
                let x = [
                    b.bcsel(odd, hi0, lo0),
                    b.bcsel(odd, lo1, hi0),
                    b.bcsel(odd, hi1, lo1),
                ];
                for k in 0..3 {
                    c[k as usize] = b.vec2(
                        b.u2f32(b.iand_imm(x[k as usize], 0xff)),
                        b.u2f32(b.ushr_imm(x[k as usize], 8)),
                    );
                }
            }
            for k in 0..2 {
                h[k as usize][r as usize] = self.lerp3(c, ux[k as usize], vx[k as usize]);
            }
        }
        let mut line = [s; 2];
        for r in 0..2 {
            let mut px = [s; 2];
            for k in 0..2 {
                let c = self.lerp3(h[k as usize], uy[r as usize], vy[r as usize]);
                let cbv = b.channel(c, 0);
                let crv = b.channel(c, 1);
                let mut rgb = [s; 3];
                rgb[0] = b.fadd(b.fmul(crv, mrv), b.channel(m[0], 3));
                rgb[1] = b.fadd(
                    b.fadd(b.fmul(cbv, mgu), b.channel(m[1], 3)),
                    b.fmul(crv, mgv),
                );
                rgb[2] = b.fadd(b.fmul(cbv, mbu), b.channel(m[2], 3));
                for i in 0..3 {
                    rgb[i as usize] = b.fsat(b.fadd(rgb[i as usize], luma[r as usize][k as usize]));
                }
                px[k as usize] = b.vec3(rgb[0], rgb[1], rgb[2]);
            }
            line[r as usize] = b.flrp(px[0], px[1], fx);
        }
        let o = b.flrp(line[0], line[1], fy);
        b.vec4(
            b.channel(o, 0),
            b.channel(o, 1),
            b.channel(o, 2),
            b.imm_float(1.0),
        )
    }

    // A level has a width, height and pitch. Both coordinates clamp before
    // adding the optional byte offset of a mip level.
    fn fetch_at(
        &self,
        t: u32,
        fmt: u32,
        base: Option<Def<'a>>,
        mut x: Def<'a>,
        mut y: Def<'a>,
        [w, h, pitch]: [Def<'a>; 3],
    ) -> Def<'a> {
        let b = self.b;
        x = b.imin(b.imax(x, b.imm_int(0)), b.iadd_imm(w, -1));
        y = b.imin(b.imax(y, b.imm_int(0)), b.iadd_imm(h, -1));
        let mut row = b.imul(y, pitch);
        if let Some(base) = base {
            row = b.iadd(row, base);
        }
        if matches!(fmt, FMT_YCC_2P | FMT_X420) {
            return self.fetch_ycc2p(t, fmt == FMT_X420, x, y, row);
        }
        if matches!(fmt, FMT_YCC422 | FMT_YCC422_YF | FMT_YCC_2P | FMT_X420) {
            return self.fetch_ycc(t, fmt, x, row, w);
        }
        if matches!(fmt, FMT_BGRA8 | FMT_RGBA8) {
            let c = b.unpack_unorm_4x8(b.texture_load(t, 1, b.iadd(row, b.ishl_imm(x, 2))));
            if fmt == FMT_RGBA8 {
                return c;
            }
            return b.vec4(
                b.channel(c, 2),
                b.channel(c, 1),
                b.channel(c, 0),
                b.channel(c, 3),
            );
        }
        if fmt == FMT_BGR10A2 {
            let w = b.texture_load(t, 1, b.iadd(row, b.ishl_imm(x, 2)));
            let mut c = [x; 3];
            for i in 0..3 {
                c[i as usize] = b.fmul_imm(
                    b.u2f32(b.iand_imm(b.ushr_imm(w, 20 - (10 * i)), 0x3ff)),
                    1.0 / 1023.0,
                );
            }
            return b.vec4(
                c[0],
                c[1],
                c[2],
                b.fmul_imm(b.u2f32(b.ushr_imm(w, 30)), 1.0 / 3.0),
            );
        }
        if fmt == FMT_XR10 {
            return self.xr10_decode(b.texture_load(t, 1, b.iadd(row, b.ishl_imm(x, 2))));
        }
        if fmt == FMT_XR10_2P {
            let w = b.texture_load(t, 1, b.iadd(row, b.ishl_imm(x, 2)));
            let aoff = b.param(1, OFFSET_ALPHA_OFF + (t * 4));
            let apitch = b.param(1, OFFSET_ALPHA_PITCH + (t * 4));
            let boff = b.iadd(b.iadd(aoff, b.imul(y, apitch)), x);
            let aw = b.texture_load(t, 1, b.iand_imm(boff, !3));
            let a8 = b.iand_imm(b.ushr(aw, b.ishl_imm(b.iand_imm(boff, 3), 3)), 0xff);
            let k = 1.0 / 255.0;
            let col = b.vec4(
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 20)), k),
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 10)), k),
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 0)), k),
                b.fmul_imm(b.u2f32(a8), k),
            );
            return b.bcsel(b.ieq_imm(a8, 0), b.imm_vec4(0.0, 0.0, 0.0, 0.0), col);
        }
        if fmt == FMT_XR10_1P {
            let w = b.texture_load(t, 1, b.iadd(row, b.ishl_imm(x, 2)));
            let r8 = self.xr10_u8(w, 20);
            let g8 = self.xr10_u8(w, 10);
            let b8 = self.xr10_u8(w, 0);
            let blk = b.iand(
                b.iand(b.ult(r8, b.imm_int(4)), b.ult(g8, b.imm_int(4))),
                b.ult(b8, b.imm_int(4)),
            );
            let trans = b.ior(b.ieq_imm(w, 0), blk);
            let k = 1.0 / 255.0;
            let col = b.vec4(
                b.fmul_imm(b.u2f32(r8), k),
                b.fmul_imm(b.u2f32(g8), k),
                b.fmul_imm(b.u2f32(b8), k),
                b.imm_float(1.0),
            );
            return b.bcsel(trans, b.imm_vec4(0.0, 0.0, 0.0, 0.0), col);
        }
        if fmt == FMT_RGBA16U {
            let off = b.iadd(row, b.ishl_imm(x, 3));
            let w0 = b.texture_load(t, 1, off);
            let w1 = b.texture_load(t, 1, b.iadd_imm(off, 4));
            let k = 1.0 / 255.0;
            return b.vec4(
                b.fmul_imm(b.u2f32(b.iand_imm(b.ushr_imm(w0, 8), 0xff)), k),
                b.fmul_imm(b.u2f32(b.iand_imm(b.ushr_imm(w0, 24), 0xff)), k),
                b.fmul_imm(b.u2f32(b.iand_imm(b.ushr_imm(w1, 8), 0xff)), k),
                b.fmul_imm(b.u2f32(b.iand_imm(b.ushr_imm(w1, 24), 0xff)), k),
            );
        }
        if matches!(fmt, FMT_RGBA16F | FMT_RGBA16F_RAW) {
            let off = b.iadd(row, b.ishl_imm(x, 3));
            let lo = b.unpack_half_2x16(b.texture_load(t, 1, off));
            let hi = b.unpack_half_2x16(b.texture_load(t, 1, b.iadd_imm(off, 4)));
            if fmt == FMT_RGBA16F_RAW {
                return b.vec4(
                    b.channel(lo, 0),
                    b.channel(lo, 1),
                    b.channel(hi, 0),
                    b.channel(hi, 1),
                );
            }
            return b.vec4(
                b.fsat(b.channel(lo, 0)),
                b.fsat(b.channel(lo, 1)),
                b.fsat(b.channel(hi, 0)),
                b.fsat(b.channel(hi, 1)),
            );
        }
        let bpp = if fmt == FMT_RG8 { 2 } else { 1 };
        let off = b.iadd(row, if bpp == 2 { b.ishl_imm(x, 1) } else { x });
        let word = b.texture_load(t, 1, b.iand_imm(off, !3));
        let sh = b.ishl_imm(b.iand_imm(off, 3), 3);
        let bits = b.ushr(word, sh);
        let v = b.fmul_imm(b.u2f32(b.iand_imm(bits, 0xff)), 1.0 / 255.0);
        if bpp == 1 {
            return b.vec4(v, v, v, v);
        }
        let a = b.fmul_imm(b.u2f32(b.iand_imm(b.ushr_imm(bits, 8), 0xff)), 1.0 / 255.0);
        b.vec4(v, v, v, a)
    }

    pub(super) fn fetch(
        &self,
        t: u32,
        fmt: u32,
        x: Def<'a>,
        y: Def<'a>,
        [w, h, pitch]: [Def<'a>; 3],
    ) -> Def<'a> {
        self.fetch_at(t, fmt, None, x, y, [w, h, pitch])
    }

    pub(super) fn bilinear(
        &self,
        t: u32,
        fmt: u32,
        base: Option<Def<'a>>,
        s: Def<'a>,
        tt: Def<'a>,
        [w, h, pitch]: [Def<'a>; 3],
    ) -> Def<'a> {
        let b = self.b;
        let fs0 = b.ffloor(s);
        let ft0 = b.ffloor(tt);
        let fx = b.fsub(s, fs0);
        let fy = b.fsub(tt, ft0);
        let x0 = b.f2i32(fs0);
        let y0 = b.f2i32(ft0);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let c00 = self.fetch_at(t, fmt, base, x0, y0, [w, h, pitch]);
        let c10 = self.fetch_at(t, fmt, base, x1, y0, [w, h, pitch]);
        let c01 = self.fetch_at(t, fmt, base, x0, y1, [w, h, pitch]);
        let c11 = self.fetch_at(t, fmt, base, x1, y1, [w, h, pitch]);
        let top = b.flrp(c00, c10, fx);
        let bot = b.flrp(c01, c11, fx);
        b.flrp(top, bot, fy)
    }

    pub(super) fn sample(&self, t: u32, fmt: u32, linear: bool, uv: Def<'a>) -> Def<'a> {
        let b = self.b;
        let pf = b.param(4, t * 32);
        let pi = b.param(4, (t * 32) + 16);
        let w = b.channel(pi, 0);
        let h = b.channel(pi, 1);
        let pitch = b.channel(pi, 2);
        let mut s = b.fmul(b.channel(uv, 0), b.channel(pf, 0));
        let mut tt = b.fmul(b.channel(uv, 1), b.channel(pf, 1));
        if !linear {
            return self.fetch(
                t,
                fmt,
                b.f2i32(b.ffloor(s)),
                b.f2i32(b.ffloor(tt)),
                [w, h, pitch],
            );
        }
        s = b.fadd_imm(s, -0.5);
        tt = b.fadd_imm(tt, -0.5);
        if matches!(fmt, FMT_YCC_2P | FMT_X420) && !self.ycc_texels() {
            return self.sample_ycc2p(t, fmt == FMT_X420, s, tt, pf, pi);
        }
        let c = self.bilinear(t, fmt, None, s, tt, [w, h, pitch]);
        if !self.next(t) {
            return c;
        }
        let next = b.param(4, OFFSET_NEXT + (t * 16));
        let mix = b.param(1, OFFSET_NEXT_MIX + (t * 4));
        let nw = b.channel(next, 0);
        let nh = b.channel(next, 1);
        let ns = b.fadd_imm(b.fmul(b.channel(uv, 0), b.i2f32(nw)), -0.5);
        let nt = b.fadd_imm(b.fmul(b.channel(uv, 1), b.i2f32(nh)), -0.5);
        b.flrp(
            c,
            self.bilinear(
                t,
                fmt,
                Some(b.channel(next, 3)),
                ns,
                nt,
                [nw, nh, b.channel(next, 2)],
            ),
            mix,
        )
    }

    // The hardware path offsets both coordinates by 1/512 texel.
    pub(super) fn blur_sample(&self, uv: Def<'a>) -> Def<'a> {
        let b = self.b;
        if !self.blur_tmu() {
            return self.sample(0, self.format(0), self.linear(0), uv);
        }
        let scale = b.param(2, 0);
        let crop = b.param(4, OFFSET_BLUR_CROP);
        let mut xy = b.fsub(b.fmul(uv, scale), b.channels(crop, 3));
        xy = b.fmul(b.fadd_imm(xy, 1.0 / 512.0), b.channels(crop, 12));
        b.reference_txl(xy)
    }

    pub(super) fn fetch_zero(
        &self,
        t: u32,
        fmt: u32,
        x: Def<'a>,
        y: Def<'a>,
        [w, h, pitch]: [Def<'a>; 3],
    ) -> Def<'a> {
        let b = self.b;
        let oob = b.ior(
            b.ior(b.ilt_imm(x, 0), b.ige(x, w)),
            b.ior(b.ilt_imm(y, 0), b.ige(y, h)),
        );
        b.bcsel(
            oob,
            b.imm_vec4(0.0, 0.0, 0.0, 0.0),
            self.fetch(t, fmt, x, y, [w, h, pitch]),
        )
    }

    pub(super) fn cs_bilinear(
        &self,
        t: u32,
        fmt: u32,
        mut s: Def<'a>,
        mut tt: Def<'a>,
        [w, h, pitch]: [Def<'a>; 3],
    ) -> Def<'a> {
        let b = self.b;
        s = b.fadd_imm(s, -0.5);
        tt = b.fadd_imm(tt, -0.5);
        let fs0 = b.ffloor(s);
        let ft0 = b.ffloor(tt);
        let fx = b.fsub(s, fs0);
        let fy = b.fsub(tt, ft0);
        let x0 = b.f2i32(fs0);
        let y0 = b.f2i32(ft0);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let c00 = self.fetch_zero(t, fmt, x0, y0, [w, h, pitch]);
        let c10 = self.fetch_zero(t, fmt, x1, y0, [w, h, pitch]);
        let c01 = self.fetch_zero(t, fmt, x0, y1, [w, h, pitch]);
        let c11 = self.fetch_zero(t, fmt, x1, y1, [w, h, pitch]);
        let top = b.flrp(c00, c10, fx);
        let bot = b.flrp(c01, c11, fx);
        b.flrp(top, bot, fy)
    }

    pub(super) fn tlb_dst(
        &self,
        xr10: bool,
        f16: bool,
        xr2p: bool,
        xr1p: bool,
        raw_out: bool,
    ) -> Def<'a> {
        let b = self.b;
        if xr2p {
            let w = b.reference_tlb(0, 0);
            let a8 = b.iand_imm(b.reference_tlb(1, 0), 0xff);
            let k = 1.0 / 255.0;
            let col = b.vec4(
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 20)), k),
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 10)), k),
                b.fmul_imm(b.u2f32(self.xr10_u8(w, 0)), k),
                b.fmul_imm(b.u2f32(a8), k),
            );
            return b.bcsel(b.ieq_imm(a8, 0), b.imm_vec4(0.0, 0.0, 0.0, 0.0), col);
        }
        if xr1p {
            let w = b.reference_tlb(0, 0);
            let r8 = self.xr10_u8(w, 20);
            let g8 = self.xr10_u8(w, 10);
            let b8 = self.xr10_u8(w, 0);
            let dark = b.ior(
                b.ieq_imm(w, 0),
                b.iand(
                    b.iand(b.ult(r8, b.imm_int(4)), b.ult(g8, b.imm_int(4))),
                    b.ult(b8, b.imm_int(4)),
                ),
            );
            let k = 1.0 / 255.0;
            let col = b.vec4(
                b.fmul_imm(b.u2f32(r8), k),
                b.fmul_imm(b.u2f32(g8), k),
                b.fmul_imm(b.u2f32(b8), k),
                b.imm_float(1.0),
            );
            return b.bcsel(dark, b.imm_vec4(0.0, 0.0, 0.0, 0.0), col);
        }
        if xr10 {
            return self.xr10_decode(b.reference_tlb(0, 0));
        }
        let c = [0, 1, 2, 3].map(|i| b.reference_tlb(0, i));
        if f16 && !raw_out {
            return b.vec4(b.fsat(c[0]), b.fsat(c[1]), b.fsat(c[2]), b.fsat(c[3]));
        }
        b.vec4(c[0], c[1], c[2], c[3])
    }

    pub(super) fn vblur_box(&self, u: Def<'a>, v: Def<'a>, r: Def<'a>) -> Def<'a> {
        let b = self.b;
        let pf = b.param(4, 0);
        let pi = b.param(4, 16);
        let w = b.channel(pi, 0);
        let h = b.channel(pi, 1);
        let pitch = b.channel(pi, 2);
        let x = b.fmul(u, b.channel(pf, 0));
        let y = b.fmul(v, b.channel(pf, 1));
        let rp = b.bcsel(b.flt_imm(r, 2.0), b.fadd_imm(b.fmul_imm(r, 0.5), 1.0), r);
        let hw = b.bcsel(
            b.fge(b.imm_float(1.0), rp),
            b.imm_float(0.5),
            b.fmul_imm(rp, 1.5),
        );
        let mut x0 = b.f2i32(b.ffloor(b.fadd_imm(b.fsub(x, hw), 0.5)));
        let mut x1 = b.imax(x0, b.f2i32(b.ffloor(b.fadd_imm(b.fadd(x, hw), -0.5))));
        let mut y0 = b.f2i32(b.ffloor(b.fadd_imm(b.fsub(y, hw), 0.5)));
        let mut y1 = b.imax(y0, b.f2i32(b.ffloor(b.fadd_imm(b.fadd(y, hw), -0.5))));
        let wm1 = b.iadd_imm(w, -1);
        let hm1 = b.iadd_imm(h, -1);
        let z = b.imm_int(0);
        x0 = b.imin(b.imax(x0, z), wm1);
        x1 = b.imin(b.imax(x1, z), wm1);
        y0 = b.imin(b.imax(y0, z), hm1);
        y1 = b.imin(b.imax(y1, z), hm1);
        let row0 = b.imul(y0, pitch);
        let row1 = b.imul(b.iadd_imm(y1, 1), pitch);
        let col0 = b.ishl_imm(x0, 4);
        let col1 = b.ishl_imm(b.iadd_imm(x1, 1), 4);
        let sa = b.texture_load(0, 4, b.iadd(row0, col0));
        let sb = b.texture_load(0, 4, b.iadd(row0, col1));
        let sc = b.texture_load(0, 4, b.iadd(row1, col0));
        let sd = b.texture_load(0, 4, b.iadd(row1, col1));
        let cnt = b.imul(b.iadd_imm(b.isub(x1, x0), 1), b.iadd_imm(b.isub(y1, y0), 1));
        let sum = b.fadd(b.fsub(b.fsub(sd, sb), sc), sa);
        b.fdiv(sum, b.i2f32(cnt))
    }
}
