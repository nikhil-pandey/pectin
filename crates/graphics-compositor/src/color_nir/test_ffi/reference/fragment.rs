//! Stage inputs, shape coverage and fragment operations from mfws.c at 8caee5f.
use super::{Def, Reference, values::*};

impl<'a> Reference<'a> {
    // Use a hard edge at sub-pixel widths near zero.
    fn edge_cov(&self, d: Def<'a>, px: Def<'a>) -> Def<'a> {
        let b = self.b;
        let soft = b.fsat(b.fadd_imm(b.fdiv(d, b.fmax(px, b.imm_float(1e-09))), 0.5));
        let hard = b.bcsel(b.fge_imm(d, 0.0), b.imm_float(1.0), b.imm_float(0.0));
        b.bcsel(b.flt_imm(px, 1e-09), hard, soft)
    }

    pub(super) fn footprint(&self, a: Def<'a>) -> Def<'a> {
        let b = self.b;
        let dx = b.ddx(a);
        let dy = b.ddy(a);
        b.fsqrt(b.fadd(b.fmul(dx, dx), b.fmul(dy, dy)))
    }

    // Rounded-rectangle shadow coverage uses seven stage coefficients.
    fn rr_gaussian(&self, u: Def<'a>, v: Def<'a>, s: u32) -> Def<'a> {
        let b = self.b;
        let k0 = b.param(4, OFFSET_ST + (s * 48));
        let k1 = b.param(4, (OFFSET_ST + (s * 48)) + 16);
        let x = b.fabs(u);
        let y = b.fabs(v);
        let r = b.fsqrt(b.fadd(b.fmul(x, x), b.fmul(y, y)));
        let mn = b.fmin(x, y);
        let mx = b.fmax(x, y);
        let mut t = b.bcsel(b.flt_imm(mx, 1e-12), b.imm_float(0.0), b.fdiv(mn, mx));
        t = b.fsat(t);
        let t2 = b.fmul(t, t);
        let mut poly = b.fadd(b.fmul(b.channel(k0, 0), t), b.channel(k0, 1));
        poly = b.fadd(b.fmul(poly, t), b.channel(k0, 2));
        poly = b.fadd(b.fmul(poly, t), b.channel(k0, 3));
        poly = b.fadd(b.fmul(poly, t), b.channel(k1, 0));
        let mut d = b.fsub(b.fadd_imm(r, -1.0), b.fmul(b.fmul(r, t2), poly));
        let g = b.fadd(
            b.fmul(
                b.fmul(b.fsub(b.imm_float(3.0), b.fmul_imm(t, 2.0)), t2),
                b.channel(k1, 2),
            ),
            b.channel(k1, 1),
        );
        d = b.fmul(d, g);
        let h = b.fsat(b.fadd_imm(b.fmul_imm(d, 0.25), 0.5));
        let e = b.fadd_imm(b.fmul_imm(h, 4.0), -2.0);
        let e2 = b.fmul(e, e);
        let mut q = b.fadd_imm(b.fmul_imm(e2, 0.0029545), -0.0344543);
        q = b.fadd_imm(b.fmul(q, e2), 0.1682129);
        q = b.fadd_imm(b.fmul(q, e2), -0.5605469);
        b.fsat(b.fadd_imm(b.fmul(q, e), 0.5))
    }

    // Rectangular signed distance and normal.
    fn sdf_image(&self, u: Def<'a>, v: Def<'a>) -> Def<'a> {
        let b = self.b;
        let a0 = b.param(4, OFFSET_ST);
        let a1 = b.param(4, OFFSET_ST + 16);
        let zero = b.imm_float(0.0);
        let one = b.imm_float(1.0);
        let ax = b.fabs(u);
        let ay = b.fabs(v);
        let sx = b.bcsel(b.fge_imm(u, 0.0), one, b.imm_float(-1.0));
        let sy = b.bcsel(b.fge_imm(v, 0.0), one, b.imm_float(-1.0));

        let qx = b.fsub(ax, b.channel(a0, 0));
        let qy = b.fsub(ay, b.channel(a0, 1));
        let qgt = b.flt(qy, qx);
        let r0 = b.fmax(qx, qy);
        let r1 = b.bcsel(qgt, one, zero);
        let r2 = b.bcsel(qgt, zero, one);
        let n1x = b.fmul(r1, sx);
        let n1y = b.fmul(r2, sy);
        let a0y = b.channel(a0, 1);
        let mut n2x = u;
        let mut n2y = b.bcsel(
            b.fneu(a0y, zero),
            b.fdiv(b.fmul(b.channel(a0, 0), v), a0y),
            v,
        );
        let l2 = b.fadd(b.fmul(n2x, n2x), b.fmul(n2y, n2y));
        let il2 = b.bcsel(b.fgt_imm(l2, 0.0), b.fdiv(one, b.fsqrt(l2)), one);
        n2x = b.fmul(n2x, il2);
        n2y = b.fmul(n2y, il2);
        let rnd = b.channel(a0, 3);
        let mut nx = b.flrp(n1x, n2x, rnd);
        let mut ny = b.flrp(n1y, n2y, rnd);
        let ln = b.fadd(b.fmul(nx, nx), b.fmul(ny, ny));
        let iln = b.bcsel(b.fgt_imm(ln, 0.0), b.fdiv(one, b.fsqrt(ln)), one);
        nx = b.fmul(nx, iln);
        ny = b.fmul(ny, iln);
        let ox = b.fadd(b.fmul(b.channel(a1, 0), nx), b.fmul(b.channel(a1, 1), ny));
        let oy = b.fadd(b.fmul(b.channel(a1, 2), nx), b.fmul(b.channel(a1, 3), ny));
        b.vec4(r0, ox, oy, one)
    }

    // The stage-0 texture contributes distance, both normal components and alpha.
    fn sdf_sample(&self, uv0: Def<'a>) -> Def<'a> {
        let b = self.b;
        let input = self.input(0);
        if input == IN_RSD {
            return self.sdf_image(b.channel(uv0, 0), b.channel(uv0, 1));
        }
        let t = self.sample(0, self.format(0), self.linear(0), uv0);
        if input == IN_DFR {
            let a = b.param(4, OFFSET_ST);
            return b.vec4(
                b.fadd(b.fmul(b.channel(a, 0), b.channel(t, 0)), b.channel(a, 1)),
                b.fadd(b.fmul(b.channel(a, 2), b.channel(t, 1)), b.channel(a, 3)),
                b.fadd(b.fmul(b.channel(a, 2), b.channel(t, 2)), b.channel(a, 3)),
                b.imm_float(1.0),
            );
        }
        if input == IN_DFA {
            let a = b.param(2, OFFSET_ST);
            return b.vec4(
                b.fadd(b.fmul(b.channel(a, 0), b.channel(t, 3)), b.channel(a, 1)),
                b.channel(t, 1),
                b.channel(t, 2),
                b.imm_float(1.0),
            );
        }
        t
    }

    fn sdf_rim_cov(&self, d: Def<'a>, mut fw: Def<'a>, w: Def<'a>, soft: Def<'a>) -> Def<'a> {
        let b = self.b;
        let zero = b.imm_float(0.0);
        fw = b.fmax(fw, b.imm_float(0.0001));
        let a = b.fmul(
            b.fsat(b.fadd_imm(b.fdiv(b.fsub(w, d), fw), 0.5)),
            b.fsat(b.fadd_imm(b.fdiv(d, fw), 0.5)),
        );
        let t = b.bcsel(
            b.fneu(w, zero),
            b.fsat(b.fdiv(b.fsub(d, b.fmul_imm(fw, 0.25)), w)),
            zero,
        );
        let e = b.fadd_imm(
            b.fmul_imm(b.fsat(b.fadd_imm(b.fmul_imm(t, 0.5), 0.5)), 4.0),
            -2.0,
        );
        let e2 = b.fmul(e, e);
        let mut q = b.fadd_imm(b.fmul_imm(e2, 0.0029545), -0.0344543);
        q = b.fadd_imm(b.fmul(q, e2), 0.1682129);
        q = b.fadd_imm(b.fmul(q, e2), -0.5605469);
        let asoft = b.fsat(b.fmul(b.fmul_imm(a, 2.0), b.fadd_imm(b.fmul(q, e), 0.5)));
        b.bcsel(b.fneu(soft, zero), asoft, b.fsat(a))
    }

    fn dkf_band(
        &self,
        l: Def<'a>,
        fw: Def<'a>,
        w: Def<'a>,
        lit: Def<'a>,
        threshold: Def<'a>,
        soft: Def<'a>,
    ) -> Def<'a> {
        let b = self.b;
        let zero = b.imm_float(0.0);
        let one = b.imm_float(1.0);
        let t = b.bcsel(b.fneu(w, zero), b.fsat(b.fdiv(l, w)), one);
        let f0 = b.bcsel(b.flt(t, one), one, zero);
        let f = b.flrp(f0, b.fsub(one, t), soft);
        let aa = b.fmul(
            b.fmul(b.fsat(b.fadd_imm(b.fdiv(l, fw), 0.5)), f),
            b.fsat(b.fadd_imm(b.fdiv(b.fsub(w, l), fw), 0.5)),
        );
        let den = b.fmax(b.fsub(one, threshold), b.imm_float(0.0001));
        b.fmul(aa, b.fsat(b.fdiv(b.fsub(lit, threshold), den)))
    }

    fn stage_input(&self, s: u32, uv: Def<'a>, dst: Option<Def<'a>>) -> Def<'a> {
        let b = self.b;
        let input = self.input(s);
        let one = b.imm_float(1.0);
        let zero = b.imm_float(0.0);
        if matches!(
            input,
            IN_TEX
                | IN_XRG
                | IN_SXR
                | IN_SAR
                | IN_ARA
                | IN_ARX
                | IN_AAAA
                | IN_RRRR
                | IN_GGGG
                | IN_BBBB
                | IN_INV
                | IN_AAA1
                | IN_RRR1
                | IN_RRRG
                | IN_DFR
                | IN_DFA
        ) {
            let t = self.color_program(s, self.sample(s, self.format(s), self.linear(s), uv));
            let green = b.channel(t, if self.format(s) == FMT_RG8 { 3 } else { 1 });
            match input {
                IN_XRG => {
                    return b.vec4(b.channel(t, 0), b.channel(t, 1), b.channel(t, 2), one);
                }
                IN_SXR => {
                    return b.vec4(green, b.channel(t, 0), b.channel(t, 3), one);
                }
                IN_SAR => {
                    return b.vec4(green, b.channel(t, 0), b.channel(t, 3), b.channel(t, 2));
                }
                IN_ARA => {
                    return b.vec4(b.channel(t, 3), b.channel(t, 2), green, b.channel(t, 0));
                }
                IN_ARX => {
                    return b.vec4(b.channel(t, 3), b.channel(t, 2), green, one);
                }
                IN_AAAA => {
                    return self.splat(b.channel(t, 3));
                }
                IN_RRRR => {
                    return self.splat(b.channel(t, 0));
                }
                IN_GGGG => {
                    return self.splat(green);
                }
                IN_BBBB => {
                    return self.splat(b.channel(t, 2));
                }
                IN_INV => {
                    return b.fsub(self.splat(one), t);
                }
                IN_AAA1 => {
                    let a = b.channel(t, 3);
                    return b.vec4(a, a, a, one);
                }
                IN_RRR1 => {
                    let r = b.channel(t, 0);
                    return b.vec4(r, r, r, one);
                }
                IN_RRRG => {
                    let r = b.channel(t, 0);
                    return b.vec4(r, r, r, green);
                }
                _ => {
                    return t;
                }
            }
        }
        let u = b.channel(uv, 0);
        let v = b.channel(uv, 1);
        match input {
            IN_BLK => b.vec4(zero, zero, zero, one),
            IN_ZERO => self.splat(zero),
            IN_DST => dst.expect("destination stage"),
            IN_CIR => {
                let r = b.fsqrt(b.fadd(b.fmul(u, u), b.fmul(v, v)));
                let p = b.fmul_imm(b.fadd(self.footprint(u), self.footprint(v)), 0.5);
                self.splat(self.edge_cov(b.fsub(one, r), p))
            }
            IN_SQR => {
                let cu = self.edge_cov(b.fsub(one, b.fabs(u)), self.footprint(u));
                let cv = self.edge_cov(b.fsub(one, b.fabs(v)), self.footprint(v));
                self.splat(b.fmul(cu, cv))
            }
            IN_RRG => self.splat(self.rr_gaussian(u, v, s)),
            IN_RSD => {
                let a = b.param(2, OFFSET_ST + (s * 48));
                let d = b.fmax(
                    b.fsub(b.fabs(u), b.channel(a, 0)),
                    b.fsub(b.fabs(v), b.channel(a, 1)),
                );
                self.splat(b.fsat(b.fsub(b.imm_float(0.5), d)))
            }
            IN_REF => {
                let fw = b.fmax(
                    b.fmax(self.footprint(u), self.footprint(v)),
                    b.imm_float(0.0001),
                );
                let d = b.fsub(b.fmax(b.fabs(u), b.fabs(v)), one);
                self.splat(b.fsat(b.fsub(b.imm_float(0.5), b.fdiv(d, fw))))
            }
            _ => self.splat(one),
        }
    }

    pub(super) fn fragment_stages(
        &self,
        col: Def<'a>,
        uv0: Def<'a>,
        uv1: Def<'a>,
        one: Def<'a>,
        ma: Def<'a>,
        dst: Option<Def<'a>>,
    ) -> Def<'a> {
        let b = self.b;
        let out;
        match self.op() {
            OP_IMG => {
                if self.texfn_id() == TF_CMA {
                    let cs = b.fsat(col);
                    let ca = b.channel(cs, 3);
                    return self.with_alpha(b.fmul(b.channels(cs, 0x7), ca), ca);
                }
                let c = self.stage_input(0, uv0, dst);
                if self.texfn_id() == TF_NONE {
                    out = b.fmul(c, col);
                } else {
                    out = self.texfn(
                        self.texfn_id(),
                        c,
                        b.fmax(ma, b.imm_float(0.0)),
                        (self.texfn_id() == TF_MIX).then(|| self.stage_input(1, uv1, dst)),
                    );
                }
            }
            OP_MUA | OP_M1A => {
                let mut m = b.channel(self.stage_input(1, uv1, dst), 3);
                if self.op() == OP_M1A {
                    m = b.fsub(one, m);
                }
                let tinted = b.fmul(self.stage_input(0, uv0, dst), col);
                out = b.fmul(
                    if self.blend() == SB_ADC {
                        self.round_rgba(tinted)
                    } else {
                        tinted
                    },
                    self.splat(m),
                );
            }
            OP_SHADOW => {
                let z = b.imm_float(0.0);
                out = b.vec4(z, z, z, b.channel(self.stage_input(0, uv0, dst), 3));
            }
            OP_PNC => {
                let a0 = b.channel(self.stage_input(0, uv0, dst), 3);
                let a1 = b.channel(self.stage_input(1, uv1, dst), 3);
                out = b.fmul(col, self.splat(b.fmul(a0, b.fsub(one, a1))));
            }
            OP_BDS => {
                let a0 = b.channel(self.stage_input(0, uv0, dst), 3);
                out = b.flrp(
                    self.stage_input(1, uv1, dst),
                    dst.expect("backdrop destination"),
                    a0,
                );
            }
            OP_BVC | OP_VCM => {
                let c0 = self.stage_input(0, uv0, dst);
                let w = b.fmul(b.channel(c0, 3), b.fmax(ma, b.imm_float(0.0)));
                let x = if self.op() == OP_BVC {
                    self.stage_input(1, uv1, dst)
                } else {
                    dst.expect("destination matrix")
                };
                let ok = b.param(1, OFFSET_VCM_OK);
                let faint = b.fmul_imm(if self.op() == OP_BVC { x } else { c0 }, 51.0 / 256.0);
                out = b.bcsel(b.ine_imm(ok, 0), self.vcm(OFFSET_VCM, x, w, true), faint);
            }
            OP_LRP => {
                let s0 = self.stage_input(0, uv0, dst);
                let s1 = self.stage_input(1, uv1, dst);
                out = b.flrp(s1, s0, b.fsat(b.channel(col, 3)));
            }
            OP_ADD => {
                let s0 = self.stage_input(0, uv0, dst);
                let s1 = self.stage_input(1, uv1, dst);
                out = b.fsat(b.fadd(s1, s0));
            }
            OP_SPL | OP_S1A => {
                let mut a0 = b.channel(self.stage_input(0, uv0, dst), 3);
                if self.op() == OP_S1A {
                    a0 = b.fsub(one, a0);
                }
                out = b.fmul(col, self.splat(a0));
            }
            OP_SDF_OUT => {
                out = self.sdf_sample(uv0);
            }
            OP_SDF_RIM => {
                let hk0 = b.param(2, OFFSET_HK);
                let in0 = self.input(0);
                let u = b.channel(uv0, 0);
                let v = b.channel(uv0, 1);
                let d;
                let fw;
                if in0 == IN_REF {
                    d = b.fsub(b.fmax(b.fabs(u), b.fabs(v)), one);
                    fw = b.fadd(b.fabs(b.ddx(d)), b.fabs(b.ddy(d)));
                } else {
                    let sd = self.sdf_sample(uv0);
                    let mut su = u;
                    let mut sv = v;
                    if in0 == IN_TEX {
                        let pf = b.param(2, 0);
                        su = b.fmul(u, b.channel(pf, 0));
                        sv = b.fmul(v, b.channel(pf, 1));
                    }
                    fw = b.fmul_imm(
                        b.fadd(
                            b.fadd(b.fabs(b.ddx(su)), b.fabs(b.ddy(su))),
                            b.fadd(b.fabs(b.ddx(sv)), b.fabs(b.ddy(sv))),
                        ),
                        0.5,
                    );
                    d = b.channel(sd, 0);
                }
                let cov = self.sdf_rim_cov(d, fw, b.channel(hk0, 0), b.channel(hk0, 1));
                b.demote_if(b.fge(b.imm_float(0.0), cov));
                out = b.fmul(col, self.splat(cov));
            }
            OP_SDF_DKF => {
                let sd = self.sdf_sample(uv0);
                let u0 = b.param(4, OFFSET_HK);
                let u1 = b.param(4, OFFSET_HK + 16);
                let u2 = b.param(4, OFFSET_HK + 32);
                let u3 = b.param(4, OFFSET_HK + 48);
                let u4 = b.param(4, OFFSET_HK + 64);
                let u5 = b.param(4, OFFSET_HK + 80);
                let u6 = b.param(4, OFFSET_HK + 96);
                let zero = b.imm_float(0.0);
                let nx = b.channel(sd, 1);
                let ny = b.channel(sd, 2);
                let nl = b.fsqrt(b.fadd(b.fmul(nx, nx), b.fmul(ny, ny)));
                let inv = b.bcsel(b.fgt_imm(nl, 1e-06), b.fdiv(one, nl), zero);
                let nsc = b.bcsel(b.fneu(b.channel(u4, 2), zero), inv, one);
                let l = b.fmul(b.fsub(b.fneg(b.channel(sd, 0)), b.channel(u2, 3)), nsc);
                let lit = b.fmul(
                    b.fadd(b.fmul(b.channel(u0, 3), nx), b.fmul(b.channel(u1, 0), ny)),
                    inv,
                );
                let fw = b.fmax(
                    b.fadd(b.fabs(b.ddx(l)), b.fabs(b.ddy(l))),
                    b.imm_float(0.0001),
                );
                let soft = b.channel(u2, 2);
                let h0 = self.dkf_band(l, fw, b.channel(u0, 0), lit, b.channel(u0, 1), soft);
                let h1 =
                    self.dkf_band(l, fw, b.channel(u1, 1), b.fneg(lit), b.channel(u1, 2), soft);
                let h2 = self.dkf_band(l, fw, b.channel(u3, 0), lit, b.channel(u3, 1), one);
                let h3 = self.dkf_band(l, fw, b.channel(u3, 3), b.fneg(lit), b.channel(u4, 0), one);
                let hsum = b.fadd(b.fadd(h0, h1), b.fadd(h2, h3));
                b.demote_if(b.ior(b.flt_imm(hsum, 0.0001), b.flt_imm(l, -5.0)));
                let g0 = b.fdiv(
                    h0,
                    b.fmax(
                        b.fsub(b.fadd(one, b.channel(u0, 2)), b.fmul(b.channel(u0, 2), h0)),
                        b.imm_float(0.0001),
                    ),
                );
                let g1 = b.fdiv(
                    h1,
                    b.fmax(
                        b.fsub(b.fadd(one, b.channel(u1, 3)), b.fmul(b.channel(u1, 3), h1)),
                        b.imm_float(0.0001),
                    ),
                );
                let g2 = b.fdiv(
                    h2,
                    b.fmax(
                        b.fsub(b.fadd(one, b.channel(u3, 2)), b.fmul(b.channel(u3, 2), h2)),
                        b.imm_float(0.0001),
                    ),
                );
                let g3 = b.fdiv(
                    h3,
                    b.fmax(
                        b.fsub(b.fadd(one, b.channel(u4, 1)), b.fmul(b.channel(u4, 1), h3)),
                        b.imm_float(0.0001),
                    ),
                );
                let gk = b.fadd(g0, g2);
                let gf = b.fadd(g1, g3);
                out = b.fadd(b.fmul(u5, gk), b.fmul(u6, gf));
            }
            _ => {
                out = col;
            }
        }

        out
    }
}
