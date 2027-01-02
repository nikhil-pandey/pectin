//! Independent premultiplied color operations and channel write masks.
#![forbid(unsafe_code)]
use super::{Picture, Pixel, sat};
use crate::v3d::window::{decode_half, half};
use core::array::from_fn;

fn factor(mode: u8, i: usize, s: Pixel, d: Pixel) -> f32 {
    match mode {
        0 => 0.,
        1 => 1.,
        2 => s[i],
        3 => 1. - s[i],
        4 => s[3],
        5 => 1. - s[3],
        6 => d[i],
        7 => 1. - d[i],
        8 => d[3],
        9 => 1. - d[3],
        _ if i == 3 => 1.,
        _ => s[3].min(1. - d[3]),
    }
}

pub(super) fn vibrant(
    m: &[f32; 20],
    p: [f32; 2],
    [r, g, b, a]: Pixel,
    weight: f32,
    clamp: bool,
) -> Pixel {
    let inv = 1. / a.max(1e-6);
    let [r, g, b] = [r, g, b].map(|v| v * inv);
    let [r, g, b, a]: Pixel =
        from_fn(|i| m[i] * r + m[4 + i] * g + m[8 + i] * b + m[12 + i] * a + m[16 + i]);
    let alpha = sat(a) * weight;
    let mut rgb = [r, g, b].map(|v| v * alpha);
    if p[0] > 0. {
        let mut straight = rgb.map(|v| v / alpha.max(1e-6));
        if p[1] > 0. {
            let peak = straight[0].max(straight[1]).max(straight[2]);
            if peak > p[0] {
                let scale = p[0] / peak;
                straight = straight.map(|v| v * scale);
            }
        } else {
            straight = straight.map(|v| v.clamp(-0.75, p[0]));
        }
        rgb = straight.map(|v| v * alpha);
    }
    if clamp {
        rgb = rgb.map(|v| v.max(0.).min(alpha.min(1.)));
    }
    [rgb[0], rgb[1], rgb[2], sat(alpha)]
}

impl Picture<'_> {
    pub(super) fn texture_function(&self, c: Pixel, t: f32, other: Pixel) -> Pixel {
        let [r, g, b, a] = c;
        let k = &self.tf;
        match self.texfn {
            1 => {
                let inv = 1. / a.max(1e-4);
                let u = [r, g, b].map(|v| v * inv);
                let l = sat(u[0] * 0.2126 + u[1] * 0.7152 + u[2] * 0.0722);
                let y = sat(((l * k[0] + k[1]) * l + k[2]) * l + k[3]);
                let [r, g, b] = u.map(|v| (v + (y - v) * t) * a);
                [r, g, b, a]
            }
            8 => {
                let mut out: Pixel = from_fn(|i| {
                    let mut value = self.hk[16 + i];
                    for (j, v) in c.iter().enumerate() {
                        value += self.hk[4 * j + i] * v;
                    }
                    value
                });
                out[3] = sat(out[3]);
                out
            }
            2 | 7 => {
                let with_bias = self.texfn == 2;
                let [r, g, b] = [0, 1, 2].map(|i| {
                    let value = k[i] * r + k[3 + i] * g + k[6 + i] * b;
                    if with_bias {
                        (value + k[9 + i] * a) * t
                    } else {
                        value
                    }
                });
                [r, g, b, if with_bias { a * t } else { a }]
            }
            3 if k[1] > 0. => {
                let [r, g, b] = if k[0] == 1. {
                    let peak = r.max(g).max(b).max(a);
                    let scale = a / peak.max(1e-4);
                    [r, g, b].map(|v| v * scale)
                } else {
                    let inv = 1. / a.max(1e-4);
                    let u = [r, g, b].map(|v| v * inv);
                    let peak = u[0].max(u[1]).max(u[2]);
                    let scale = if peak > k[0] && peak > 0. {
                        k[0] / peak
                    } else {
                        1.
                    };
                    u.map(|v| v * scale * a)
                };
                [r, g, b, a]
            }
            3 => c,
            5 => {
                let [r, g, b] = [r, g, b].map(|v| (v * k[0].max(0.)).min(a));
                [r, g, b, a]
            }
            _ => from_fn(|i| c[i] + (other[i] - c[i]) * sat(k[i])),
        }
    }

    pub(super) fn blend(&self, source: Pixel, d: Pixel) -> Pixel {
        let s = source.map(sat);
        let (sa, da) = (s[3], d[3]);
        let mut out = match self.blend {
            0 => s,
            1 => from_fn(|i| s[i] + d[i] * (1. - sa)),
            3 if sa == 0. => d,
            3 => from_fn(|i| {
                if i == 3 {
                    sa + da - sa * da
                } else {
                    (d[i] - sa * d[i] + (s[i] - sa + sa * d[i]).max(0.)).min(1.)
                }
            }),
            4 if self.bvcm_ok == 0 => d,
            4 => {
                // The destination matrix uses the original, unclamped stage alpha.
                let v = vibrant(&self.bvcm, self.bvcm_p, d, source[3], false);
                from_fn(|i| sat(v[i] + d[i] * (1. - v[3])))
            }
            5 => from_fn(|i| {
                if i == 3 {
                    return sat(da * (1. - sa) + sa * (1. - da) + sa * da);
                }
                let base = d[i] * (1. - sa) + s[i] * (1. - da);
                sat(base + (sa * sa * d[i] / (sa - s[i]).max(1e-4)).min(sa))
            }),
            7 => from_fn(|i| {
                if i == 3 {
                    sat(sa + da - sa * da)
                } else {
                    sat((s[i] * da).min(d[i] * sa) + s[i] * (1. - da) + d[i] * (1. - sa))
                }
            }),
            8 => from_fn(|i| sat(decode_half(half(decode_half(half(s[i])) + d[i])))),
            _ => from_fn(|i| {
                let index = if i == 3 { 3 } else { 0 };
                let src = s[i] * factor(self.blend_state[index], i, s, d);
                let dst = d[i] * factor(self.blend_state[index + 1], i, s, d);
                match self.blend_state[index + 2] {
                    1 => src - dst,
                    2 => dst - src,
                    3 => src.min(dst),
                    4 => src.max(dst),
                    _ => src + dst,
                }
            }),
        };
        if self.write_mask != 0 {
            for (i, channel) in out.iter_mut().enumerate() {
                if self.write_mask & (8 >> i) == 0 {
                    *channel = d[i];
                }
            }
        }
        out
    }
}
