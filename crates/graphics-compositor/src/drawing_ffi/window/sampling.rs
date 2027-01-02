//! CPU sampler for the standalone compositor vectors from test_mfws.c.
//! Texture rows can be padded. Only read the components of the requested texel.
use super::picture::Texture;
use super::v3d::window::decode_half;

type Pixel = [f32; 4];

pub(super) fn xr10(word: u32) -> f32 {
    (((word & 1023) as i32 - 384) * 255 / 510).clamp(0, 255) as f32
}

pub(super) fn encode_xr10(value: f32) -> u32 {
    let byte = (value.clamp(0., 1.) * 255. + 0.5) as u32;
    384 + byte * 510 / 255
}

fn interpolate([a, b, c, d]: [f32; 4], x: f32, y: f32) -> f32 {
    (a + (b - a) * x) * (1. - y) + (c + (d - c) * x) * y
}

#[derive(Clone, Copy)]
pub(super) struct Sampler<'a>(&'a Texture);

impl<'a> Sampler<'a> {
    /// # Safety
    /// Supply positive image dimensions and readable active rows of the
    /// indicated format. Supply the matching alpha or chroma plane and
    /// twelve coefficients for YCbCr textures. Keep them live for 'a.
    pub(super) unsafe fn new(texture: &'a Texture) -> Self {
        Self(texture)
    }

    pub(super) fn format(self) -> i32 {
        self.0.format
    }

    pub(super) fn scale(self) -> (f32, f32) {
        if self.0.normalized != 0 {
            (self.0.width as f32, self.0.height as f32)
        } else {
            (1., 1.)
        }
    }

    fn ycc(self, y: f32, cb: f32, cr: f32) -> Pixel {
        // SAFETY: Both YCbCr formats supply the complete three-row matrix.
        let rows = unsafe { &*self.0.matrix.cast::<[[f32; 4]; 3]>() };
        let [r, g, b] = rows.map(|[k, m, n, d]| (k * y + m * cb + n * cr + d).clamp(0., 1.));
        [r, g, b, 1.]
    }

    fn planar(self, x: usize, y: usize, row: *const u8) -> Pixel {
        let t = self.0;
        let (cw, ch) = (t.chroma_width, t.chroma_height);
        let cx = (x as f32 + 0.5) * cw as f32 / t.width as f32 - 0.5;
        let cy = (y as f32 + 0.5) * ch as f32 / t.height as f32 - 0.5;
        let (ix, iy) = (cx.floor(), cy.floor());
        let ten = t.format == 15;
        let chroma = |channel: usize| {
            let samples = core::array::from_fn(|i| {
                let px = (ix as i32 + (i & 1) as i32).clamp(0, cw - 1) as usize;
                let py = (iy as i32 + (i >> 1) as i32).clamp(0, ch - 1) as usize;
                // SAFETY: The second plane holds two interleaved components
                // per clamped chroma texel, at the indicated row pitch.
                unsafe {
                    let base = t.alpha.add(py * t.alpha_pitch as usize);
                    let index = px * 2 + channel;
                    if ten {
                        f32::from(base.cast::<u16>().add(index).read_unaligned() >> 6) * 0.25
                    } else {
                        f32::from(*base.add(index))
                    }
                }
            });
            interpolate(samples, cx - ix, cy - iy) / 255.
        };
        // SAFETY: The active luma row covers x in the declared bit depth.
        let luma = unsafe {
            if ten {
                f32::from(row.cast::<u16>().add(x).read_unaligned() >> 6) / 1020.
            } else {
                f32::from(*row.add(x)) / 255.
            }
        };
        self.ycc(luma, chroma(0), chroma(1))
    }

    fn texel(self, x: i32, y: i32) -> Pixel {
        let t = self.0;
        let x = x.clamp(0, t.width - 1) as usize;
        let y = y.clamp(0, t.height - 1) as usize;
        // SAFETY: The constructor requires the active rows of the declared
        // format. Clamp first, read whole texels only and skip any row padding.
        let rgba = unsafe {
            let row = t.base.add(y * t.pitch as usize);
            match t.format {
                0 | 1 => {
                    let mut color = row.cast::<[u8; 4]>().add(x).read().map(f32::from);
                    if t.format == 0 {
                        color.swap(0, 2);
                    }
                    color
                }
                2 => [f32::from(*row.add(x)); 4],
                4 | 8 | 9 => {
                    let alpha = if t.format == 8 {
                        *t.alpha.add(y * t.alpha_pitch as usize + x)
                    } else {
                        255
                    };
                    if alpha == 0 {
                        return [0.; 4];
                    }
                    let word = row.cast::<u32>().add(x).read_unaligned();
                    let [r, g, b] = [word >> 20, word >> 10, word].map(xr10);
                    if t.format == 9 && (word == 0 || (r < 4. && g < 4. && b < 4.)) {
                        return [0.; 4];
                    }
                    [r, g, b, f32::from(alpha)]
                }
                5 | 6 | 10 => {
                    let words = row.cast::<[u16; 4]>().add(x).read_unaligned();
                    match t.format {
                        5 => return words.map(|v| decode_half(v).clamp(0., 1.)),
                        6 => return words.map(decode_half),
                        _ => words.map(|v| f32::from(v >> 8)),
                    }
                }
                12 | 13 => {
                    let cb = usize::from(t.format != 12);
                    let k = x / 2;
                    let last = (t.width as usize).div_ceil(2) - 1;
                    let neighbor = if x & 1 != 0 {
                        (k + 1).min(last)
                    } else {
                        k.saturating_sub(1)
                    };
                    let own = row.cast::<[u8; 4]>().add(k).read().map(f32::from);
                    let other = row.cast::<[u8; 4]>().add(neighbor).read().map(f32::from);
                    let luma = own[1 - cb + (x & 1) * 2] / 255.;
                    let chroma = |i: usize| (0.75 * own[i] + 0.25 * other[i]) / 255.;
                    return self.ycc(luma, chroma(cb), chroma(cb + 2));
                }
                14 | 15 => return self.planar(x, y, row),
                _ => {
                    let [r, a] = row.cast::<[u8; 2]>().add(x).read().map(f32::from);
                    [r, r, r, a]
                }
            }
        };
        rgba.map(|v| v / 255.)
    }

    pub(super) fn sample(self, mut u: f32, mut v: f32) -> Pixel {
        let t = self.0;
        if t.normalized != 0 {
            u *= t.width as f32;
            v *= t.height as f32;
        }
        if t.linear == 0 {
            return self.texel(u.floor() as i32, v.floor() as i32);
        }
        u -= 0.5;
        v -= 0.5;
        let (x, y) = (u.floor() as i32, v.floor() as i32);
        let samples = [
            self.texel(x, y),
            self.texel(x + 1, y),
            self.texel(x, y + 1),
            self.texel(x + 1, y + 1),
        ];
        core::array::from_fn(|c| interpolate(samples.map(|s| s[c]), u - u.floor(), v - v.floor()))
    }

    pub(super) fn box_average(self, u: f32, v: f32, radius: f32) -> Pixel {
        let t = self.0;
        let (w, h) = (t.width - 1, t.height - 1);
        let r = if radius < 2. {
            radius * 0.5 + 1.
        } else {
            radius
        };
        let half = if r <= 1. { 0.5 } else { 1.5 * r };
        let span = |coord: f32, extent: i32| {
            let x = if t.normalized != 0 {
                coord * extent as f32
            } else {
                coord
            };
            let start = (x - half + 0.5).floor() as i32;
            let end = ((x + half - 0.5).floor() as i32).max(start);
            (
                start.clamp(0, extent - 1) as usize,
                end.clamp(0, extent - 1) as usize + 1,
            )
        };
        let (x0, x1) = span(u, w);
        let (y0, y1) = span(v, h);
        let point = |x, y| {
            // SAFETY: The variable blur input is a packed summed-area table
            // with an additional row and column for the exclusive upper bounds.
            unsafe {
                t.base
                    .cast::<Pixel>()
                    .add(y * t.width as usize + x)
                    .read_unaligned()
            }
        };
        let (a, b, c, d) = (point(x0, y0), point(x1, y0), point(x0, y1), point(x1, y1));
        let inv = 1. / ((x1 - x0) * (y1 - y0)) as f32;
        core::array::from_fn(|i| (d[i] - b[i] - c[i] + a[i]) * inv)
    }
}
