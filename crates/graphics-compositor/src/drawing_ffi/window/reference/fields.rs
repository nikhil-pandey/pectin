//! Coverage, rectangle distance fields and directional highlights.
#![forbid(unsafe_code)]
use super::{Picture, Pixel, Sampler, Uv, sat};
use crate::stage;

fn gaussian(e: f32) -> f32 {
    let square = e * e;
    let q = ((0.0029545 * square - 0.0344543) * square + 0.1682129) * square - 0.5605469;
    q * e + 0.5
}

pub(super) fn rounded(x: f32, y: f32, k: &[f32; 12]) -> f32 {
    let (x, y) = (x.abs(), y.abs());
    let r = (x * x + y * y).sqrt();
    let t = if x.max(y) > 1e-12 {
        sat(x.min(y) / x.max(y))
    } else {
        0.
    };
    let t2 = t * t;
    let poly = (((k[0] * t + k[1]) * t + k[2]) * t + k[3]) * t + k[4];
    let d = (r - 1. - r * t2 * poly) * ((3. - 2. * t) * t2 * k[6] + k[5]);
    sat(gaussian(sat(d * 0.25 + 0.5) * 4. - 2.))
}

fn unit(x: f32, y: f32) -> (f32, f32) {
    let square = x * x + y * y;
    if square > 0. {
        let inv = 1. / square.sqrt();
        (x * inv, y * inv)
    } else {
        (x, y)
    }
}

pub(super) fn image(u: f32, v: f32, a: &[f32; 12]) -> Pixel {
    let (qx, qy) = (u.abs() - a[0], v.abs() - a[1]);
    let sx = if u >= 0. { 1. } else { -1. };
    let sy = if v >= 0. { 1. } else { -1. };
    let (dx, dy) = if qx > qy {
        (sx, 0. * sy)
    } else {
        (0. * sx, sy)
    };
    let (x, y) = unit(u, if a[1] != 0. { a[0] * v / a[1] } else { v });
    let (nx, ny) = unit(dx + (x - dx) * a[3], dy + (y - dy) * a[3]);
    [qx.max(qy), a[4] * nx + a[5] * ny, a[6] * nx + a[7] * ny, 1.]
}

fn band(distance: f32, fw: f32, width: f32, light: f32, threshold: f32, soft: f32) -> f32 {
    let t = if width != 0. {
        sat(distance / width)
    } else {
        1.
    };
    let mut f = if t < 1. { 1. } else { 0. };
    f += ((1. - t) - f) * soft;
    let aa = sat(distance / fw + 0.5) * f * sat((width - distance) / fw + 0.5);
    aa * sat((light - threshold) / (1. - threshold).max(1e-4))
}

impl Picture<'_> {
    fn distance_pixel(&self, tex: Option<Sampler<'_>>, u: f32, v: f32) -> Pixel {
        if self.inputs[0] == stage::RSD {
            image(u, v, &self.st[0])
        } else {
            tex.expect("distance texture").sample(u, v)
        }
    }

    pub(super) fn rim(&self, tex: Option<Sampler<'_>>, uv: Uv) -> Option<Pixel> {
        let (u, v, pu, pv) = (uv.u, uv.v, uv.du.abs(), uv.dv.abs());
        let (d, fw) = if self.inputs[0] == stage::REF {
            let d = u.abs().max(v.abs()) - 1.;
            let dx = (u + pu).abs().max(v.abs()) - 1. - d;
            let dy = u.abs().max((v + pv).abs()) - 1. - d;
            (d, dx.abs() + dy.abs())
        } else {
            let sd = self.distance_pixel(tex, u, v);
            let (sx, sy) = if self.inputs[0] == stage::TEX {
                tex.expect("rim texture").scale()
            } else {
                (1., 1.)
            };
            (sd[0], 0.5 * (pu * sx + pv * sy))
        };
        let width = self.hk[0];
        let fw = fw.max(1e-4);
        let mut coverage = sat((width - d) / fw + 0.5) * sat(d / fw + 0.5);
        if self.hk[1] != 0. {
            let t = if width != 0. {
                sat((d - fw * 0.25) / width)
            } else {
                0.
            };
            coverage = coverage * 2. * gaussian(sat(t * 0.5 + 0.5) * 4. - 2.);
        }
        let coverage = sat(coverage);
        (coverage > 0.).then(|| self.color.map(|v| v * coverage))
    }

    pub(super) fn highlights(
        &self,
        tex: Option<Sampler<'_>>,
        uv: Uv,
        x: i32,
        y: i32,
    ) -> Option<Pixel> {
        let k = &self.hk;
        let distance = |u, v| {
            let sd = self.distance_pixel(tex, u, v);
            let n = (sd[1] * sd[1] + sd[2] * sd[2]).sqrt();
            let inv = if n > 1e-6 { 1. / n } else { 0. };
            let scale = if k[18] != 0. { inv } else { 1. };
            ((-sd[0] - k[11]) * scale, sd, inv)
        };
        // fwidth compares adjacent lanes of the same 2 by 2 quad.
        let (d, sd, inv) = distance(uv.u, uv.v);
        let dx = distance(uv.u + if x & 1 != 0 { -uv.du } else { uv.du }, uv.v).0;
        let dy = distance(uv.u, uv.v + if y & 1 != 0 { -uv.dv } else { uv.dv }).0;
        let fw = ((dx - d).abs() + (dy - d).abs()).max(1e-4);
        let light = k[3] * sd[1] * inv + k[4] * sd[2] * inv;
        let h = [
            band(d, fw, k[0], light, k[1], k[10]),
            band(d, fw, k[5], -light, k[6], k[10]),
            band(d, fw, k[12], light, k[13], 1.),
            band(d, fw, k[15], -light, k[16], 1.),
        ];
        if h[0] + h[1] + h[2] + h[3] < 1e-4 || d < -5. {
            return None;
        }
        let gain = |i: usize, j: usize| h[i] / (1. + k[j] - k[j] * h[i]).max(1e-4);
        let key = gain(0, 2) + gain(2, 14);
        let fill = gain(1, 7) + gain(3, 17);
        Some(core::array::from_fn(|i| key * k[20 + i] + fill * k[24 + i]))
    }
}
