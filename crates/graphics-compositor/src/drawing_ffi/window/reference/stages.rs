//! Fragment stage model. The CPU client evaluates its own formulas and uses
//! the compositor enums only to identify the operations in each vector.
#![forbid(unsafe_code)]

use super::{Picture, Pixel, Sampler, Uv, blend, fields, sat};
use crate::stage::*;
use core::array::from_fn;

fn edge(distance: f32, pixel: f32) -> f32 {
    if pixel > 1e-9 {
        sat(distance / pixel + 0.5)
    } else {
        u8::from(distance >= 0.) as f32
    }
}

fn input(kind: i32, tex: Option<Sampler<'_>>, uv: Uv, params: &[f32; 12], dst: Pixel) -> Pixel {
    let (u, v, pu, pv) = (uv.u, uv.v, uv.du.abs(), uv.dv.abs());
    let pixel = match kind {
        TEX | XRG | SXR | SAR | ARA | ARX | AAAA | RRRR | RRRG | GGGG | BBBB | INV | AAA1
        | RRR1 | DFR | DFA => tex.map_or([1.; 4], |s| s.sample(u, v)),
        _ => [1.; 4],
    };
    let [r, g, b, a] = pixel;
    let green = if tex.is_some_and(|s| s.format() == 3) {
        a
    } else {
        g
    };
    match kind {
        TEX => pixel,
        SXR => [green, r, a, 1.],
        SAR => [green, r, a, b],
        ARA => [a, b, green, r],
        ARX => [a, b, green, 1.],
        XRG => [r, g, b, 1.],
        AAAA => [a; 4],
        RRRR => [r; 4],
        GGGG => [green; 4],
        BBBB => [b; 4],
        INV => pixel.map(|c| 1. - c),
        AAA1 => [a, a, a, 1.],
        RRR1 => [r, r, r, 1.],
        RRRG => [r, r, r, green],
        BLACK => [0., 0., 0., 1.],
        ZERO => [0.; 4],
        CIR => [edge(1. - (u * u + v * v).sqrt(), 0.5 * (pu + pv)); 4],
        SQR => [edge(1. - u.abs(), pu) * edge(1. - v.abs(), pv); 4],
        DST => dst,
        RRG => [fields::rounded(u, v, params); 4],
        RSD => [sat(0.5 - (u.abs() - params[0]).max(v.abs() - params[1])); 4],
        REF => [sat(0.5 - (u.abs().max(v.abs()) - 1.) / pu.max(pv).max(1e-4)); 4],
        _ => [1.; 4],
    }
}

impl Picture<'_> {
    fn glass_coverage(&self, uv: Uv) -> Pixel {
        let (coverage, rim) = if self.glass_ok != 0 {
            let [w, h, r] = self.glass;
            let qx = uv.u.abs() - (w - r);
            let qy = uv.v.abs() - (h - r);
            let (x, y) = (qx.max(0.), qy.max(0.));
            let d = (x * x + y * y).sqrt() + qx.max(qy).min(0.) - r;
            let aa = uv.du.abs().max(uv.dv.abs()).max(1e-3);
            (sat(0.5 - d / aa), (1. - (d / aa + 1.).abs()).max(0.))
        } else {
            (1., 0.)
        };
        let alpha = (0.16 + 0.30 * rim) * coverage;
        [(alpha * 255. + 0.5) as u32 as f32 / 255.; 4]
    }

    fn blur(&self, tex: Sampler<'_>, uv: Uv) -> Pixel {
        let signs: &[(f32, f32)] = match self.blur_sym {
            2 => &[(1., 1.), (1., -1.), (-1., 1.), (-1., -1.)],
            1 => &[(1., 1.), (-1., -1.)],
            _ => &[(1., 1.)],
        };
        let mut total = [0f32; 4];
        for k in 0..self.blur_taps as usize {
            for &(sx, sy) in signs {
                let sample = tex.sample(
                    uv.u + sx * self.blur_off[2 * k],
                    uv.v + sy * self.blur_off[2 * k + 1],
                );
                for (value, c) in total.iter_mut().zip(sample) {
                    *value += self.blur_w[k] * c;
                }
            }
        }
        if self.blur_div_a != 0 {
            let inv = 1. / total[3].max(0.001);
            total = total.map(|c| c * inv);
        }
        for c in &mut total[..3] {
            *c *= self.blur_edr;
        }
        total
    }

    fn variable_blur(&self, textures: [Option<Sampler<'_>>; 2], [uv, mask]: [Uv; 2]) -> Pixel {
        let k = &self.vb;
        let fill = k[9] > 0. || k[10] > 0. || k[11] > 0.;
        let (mx, my) = if self.inputs[1] == TEX
            && let Some(t) = textures[1]
        {
            let m = t.sample(mask.u, mask.v);
            if fill { (m[0], m[1]) } else { (m[3], m[3]) }
        } else {
            (1., 1.)
        };
        let radius = k[0] * sat(mx);
        let wy = sat(my);
        let table = textures[0].expect("summed-area texture");
        let mut c = table.box_average(uv.u, uv.v, radius);
        if k[2] == 2. {
            let peer = table.box_average(uv.u, uv.v + k[3], radius);
            let inv = 1. / peer[3].max(0.001);
            c = c.map(|v| v * inv);
        } else if k[2] == 1. {
            let inv = 1. / c[3].max(0.001);
            for value in &mut c[..3] {
                *value *= inv;
            }
            c[3] = 1.;
        }
        if fill {
            let f = table.box_average(uv.u, uv.v, k[8]);
            let inv = 1. / c[3].max(1e-4);
            let (dark, light, normal) = (k[9] * wy, k[10] * wy, sat(k[11] * wy));
            for i in 0..3 {
                let un = c[i] * inv;
                let other = f[i] / f[3].max(1e-4);
                let mixed =
                    un.min(other) * dark + un.max(other) * light + (1. - (dark + light)) * un;
                c[i] = (mixed + (other - mixed) * normal) * c[3];
            }
        }
        let fade = sat(k[6] * radius + k[7]);
        let [r, g, b, a] = c.map(|v| v * fade);
        [r * self.vb_edr, g * self.vb_edr, b * self.vb_edr, a]
    }

    pub(super) fn source(
        &self,
        textures: [Option<Sampler<'_>>; 2],
        x: i32,
        y: i32,
        dst: Pixel,
    ) -> Option<Pixel> {
        let uv = self.uv.map(|[u0, v0, u1, v1]| {
            let du = (u1 - u0) / (self.x1 - self.x0) as f32;
            let dv = (v1 - v0) / (self.y1 - self.y0) as f32;
            Uv {
                u: u0 + (x as f32 + 0.5 - self.x0 as f32) * du,
                v: v0 + (y as f32 + 0.5 - self.y0 as f32) * dv,
                du,
                dv,
            }
        });
        let [a, b] = from_fn(|i| {
            if self.op == VBLUR && i == 0 {
                [0.; 4]
            } else {
                input(self.inputs[i], textures[i], uv[i], &self.st[i], dst)
            }
        });
        let alpha = sat(self.color[3]);
        Some(match self.op {
            PNC => self.color.map(|v| v * a[3] * (1. - b[3])),
            BDS => from_fn(|i| b[i] * (1. - a[3]) + dst[i] * a[3]),
            BVC | VCM if self.vcm_ok != 0 => blend::vibrant(
                &self.vcm,
                self.vcm_p,
                if self.op == BVC { b } else { dst },
                a[3] * alpha,
                true,
            ),
            BVC | VCM => (if self.op == BVC { b } else { a }).map(|v| v * (51. / 256.)),
            GLASS => self.glass_coverage(uv[0]),
            LRP => from_fn(|i| b[i] + (a[i] - b[i]) * alpha),
            ADD => from_fn(|i| b[i] + a[i]),
            SPL => self.color.map(|v| v * a[3]),
            S1A => self.color.map(|v| v * (1. - a[3])),
            BLUR => self.blur(textures[0].expect("blur texture"), uv[0]),
            VBLUR => self.variable_blur(textures, uv),
            SDF_RIM => self.rim(textures[0], uv[0])?,
            SDF_DKF => self.highlights(textures[0], uv[0], x, y)?,
            IMG if self.texfn == TF_CMA => {
                let [r, g, b, _] = self.color.map(|v| sat(v) * alpha);
                [r, g, b, alpha]
            }
            IMG if self.texfn != 0 => self.texture_function(a, alpha, b),
            COLOR => self.color,
            IMG => from_fn(|i| a[i] * self.color[i]),
            MUA => from_fn(|i| a[i] * self.color[i] * b[3]),
            M1A => from_fn(|i| a[i] * self.color[i] * (1. - b[3])),
            _ => [0., 0., 0., a[3]],
        })
    }
}
