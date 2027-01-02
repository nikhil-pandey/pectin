//! QuartzCore replay inputs from qcrp_pattern.h and the independent
//! double-precision Color blend reference used for extended-range pixels.
use super::super::{device::Buffer, dump, kernels::backdrop::hash, mfcs::half};
use super::{Run, Section, draws::Case, format};
use pectin_graphics_layout::image::decode_half;

const TARGET_SLOT: u32 = 30;
const FUSED: bool = cfg!(any(target_arch = "aarch64", target_feature = "fma"));

pub(super) fn pattern(
    buffer: &mut Buffer,
    width: u32,
    height: u32,
    pixel_format: u32,
    slot: u32,
    premultiply: bool,
) {
    rows(
        width,
        height,
        pixel_format,
        slot,
        premultiply,
        |offset, row| buffer.write_at(offset, row),
    );
}

fn rows(
    width: u32,
    height: u32,
    pixel_format: u32,
    slot: u32,
    premultiply: bool,
    mut write: impl FnMut(usize, &[u8]),
) {
    let (channels, size) = format(pixel_format);
    let premultiply = premultiply && channels == 4;
    let pitch = (width * channels * size) as usize;
    let mut row = Vec::with_capacity(pitch);
    for y in 0..height {
        row.clear();
        for x in 0..width {
            let alpha = if premultiply {
                let a = (hash(x, y, 3, slot) & 0xffff) as f32 * (1. / 65535.);
                a.max(1. / 1024.)
            } else {
                1.
            };
            for c in 0..channels {
                let bits = hash(x, y, c, slot);
                let u = if size == 1 {
                    (bits & 255) as f32 * (1. / 255.)
                } else {
                    (bits & 0xffff) as f32 * (2. / 65536.) - 0.25
                };
                let value = if premultiply && c == 3 {
                    alpha
                } else {
                    alpha * u
                };
                match size {
                    1 if !premultiply => row.push(bits as u8),
                    1 => {
                        // Match Apple Clang's contraction of the original
                        // multiply and add on targets with fused arithmetic.
                        let byte = if FUSED {
                            value.mul_add(255., 0.5)
                        } else {
                            value * 255. + 0.5
                        };
                        row.push(byte as u8);
                    }
                    2 => row.extend_from_slice(&half(value).to_ne_bytes()),
                    _ => row.extend_from_slice(&value.to_ne_bytes()),
                }
            }
        }
        write(y as usize * pitch, &row);
    }
}

fn half4(bytes: &[u8]) -> [f64; 4] {
    core::array::from_fn(|i| {
        f64::from(decode_half(u16::from_ne_bytes(bytes.as_chunks::<2>().0[i])))
    })
}

fn rounded(value: f32) -> f64 {
    f64::from(decode_half(half(value)))
}

fn multiply_add(a: f64, b: f64, c: f64) -> f64 {
    if FUSED { a.mul_add(b, c) } else { a * b + c }
}

// fixed_frag_lph_cpf, fc_blend_function 56. Unpremultiply both colors,
// transfer the destination luminance, clip, then composite both alphas.
fn blend(source: [f64; 4], destination: [f64; 4]) -> [f64; 4] {
    let floor = rounded(1e-4);
    let weights = [0.3, 0.59, 0.11].map(rounded);
    let luminance = |v: [f64; 3]| {
        let rg = multiply_add(v[0], weights[0], v[1] * weights[1]);
        multiply_add(v[2], weights[2], rg)
    };
    let (sa, da) = (source[3], destination[3]);
    let s = core::array::from_fn(|i| source[i] / sa.max(floor));
    let d = core::array::from_fn(|i| destination[i] / da.max(floor));
    let delta = luminance(d) - luminance(s);
    let mut color = s.map(|v| v + delta);
    let l = luminance(color);
    let min = color[0].min(color[1].min(color[2]));
    let max = color[0].max(color[1].max(color[2]));
    if max > 1. || min < 0. {
        let k = if delta < 0. {
            l / (l - min).max(floor)
        } else {
            (1. - l) / (max - l).max(floor)
        };
        color = color.map(|v| multiply_add(k, v - l, l));
    }
    let mut out =
        core::array::from_fn(|i| multiply_add(1. - sa, destination[i], (1. - da) * source[i]));
    for i in 0..3 {
        out[i] = multiply_add(color[i], sa * da, out[i]);
    }
    let alpha = multiply_add(sa, da, out[3]);
    out[3] = if alpha.is_nan() {
        0.
    } else {
        alpha.clamp(0., 1.)
    };
    out
}

fn channel(bytes: &[u8]) -> f64 {
    match bytes.len() {
        1 => f64::from(bytes[0]),
        2 => f64::from(decode_half(u16::from_ne_bytes(bytes.try_into().unwrap()))),
        _ => f64::from(f32::from_ne_bytes(bytes.try_into().unwrap())),
    }
}

impl Case {
    pub(super) fn initialize(&self, target: &mut Buffer) {
        let [width, height, pixel_format] = self.target;
        pattern(
            target,
            width,
            height,
            pixel_format,
            TARGET_SLOT,
            self.premultiply,
        );
    }

    fn source(&self, section: &Section<'_>, raw: &[u8]) -> Option<[f64; 4]> {
        if !self.textures.is_empty()
            || format(self.target[2]) != (4, 2)
            || !self.template.values[1]
                .iter()
                .any(|v| v.name == b"fc_blend_function" && v.bytes.first() == Some(&56))
        {
            return None;
        }
        let [_, format, offset, slot] =
            *self.template.attributes.iter().rev().find(|a| a[0] == 3)?;
        if format as u8 != 27 {
            return None;
        }
        let slot = u32::from(slot as u8);
        let stride = self.template.layouts.iter().rev().find(|l| l[0] == slot)?[1] as usize;
        let vertices = section.file(raw, format!(".vb{slot}").as_bytes())?;
        let color = offset as usize..offset as usize + 8;
        if color.end > stride || vertices.len() < stride {
            return None;
        }
        let source = &vertices[color.clone()];
        vertices
            .chunks_exact(stride)
            .all(|v| &v[color.clone()] == source)
            .then(|| half4(source))
    }

    pub(super) fn compare(
        &self,
        run: &mut Run,
        section: &Section<'_>,
        raw: &[u8],
        target: &Buffer,
        size: usize,
    ) -> bool {
        let [w, _, pixel_format] = self.target;
        let (nc, cb) = format(pixel_format);
        let (nc, cb) = (nc as usize, cb as usize);
        let name = String::from_utf8_lossy(raw);
        let reference = section.file(raw, b".ref");
        // SAFETY: The packed target prefix was initialized by pattern
        // before the completed synchronous draw.
        let bytes = unsafe { target.prefix(size) };
        dump(b"qcrp", raw, b"out", bytes);
        let oracle = self.source(section, raw).map(|source| {
            let mut before = Vec::with_capacity(size);
            rows(
                w,
                self.target[1],
                pixel_format,
                TARGET_SLOT,
                self.premultiply,
                |_, row| before.extend_from_slice(row),
            );
            (source, before)
        });
        let mut bad = 0;
        let mut closer = 0;
        let mut worst = 0.;
        let Some(reference) = reference.filter(|v| v.len() == size) else {
            check!(
                run,
                false,
                "{name}: {bad} channels differ from Apple's GPU (worst {worst})"
            );
            return false;
        };
        let pixels = bytes
            .chunks_exact(nc * cb)
            .zip(reference.chunks_exact(nc * cb));
        for (i, (output, apple)) in pixels.enumerate() {
            let (x, y) = (i % w as usize, i / w as usize);
            let exact = oracle.as_ref().and_then(|(s, before)| {
                // Rebuild the half values held by the target before the draw.
                let dst = half4(&before[i * 8..i * 8 + 8]);
                let alpha = dst[3].max(rounded(1e-4));
                let extended = dst[..3]
                    .iter()
                    .any(|&c| !(0.0..=1.0).contains(&(c / alpha)));
                extended.then(|| blend(*s, dst))
            });
            for (k, (g, r)) in output
                .chunks_exact(cb)
                .zip(apple.chunks_exact(cb))
                .enumerate()
            {
                let (actual, expected) = (channel(g), channel(r));
                let mut error = (actual - expected).abs();
                let mut tolerance = 3.;
                if cb != 1 {
                    if actual.is_nan() && expected.is_nan() {
                        continue;
                    }
                    if error.is_nan() {
                        error = 1e30;
                    }
                    tolerance = 4e-3 + 4e-3 * expected.abs();
                    // Bilinear rounding applies to image and mask even for
                    // a floating-point destination.
                    if self.linear8 && self.linear && tolerance < 3. / 255. {
                        tolerance = 3. / 255.;
                    }
                    if let Some(color) = exact
                        && error > tolerance
                        && (actual - color[k]).abs() <= (expected - color[k]).abs() + tolerance
                    {
                        closer += 1;
                        continue;
                    }
                    error /= tolerance / 4e-3;
                    tolerance = 4e-3;
                }
                if error > worst {
                    worst = error;
                }
                if error > tolerance {
                    if bad < 3 {
                        println!("  {name} ({x},{y}).{k}: V3D {actual}, Apple {expected}");
                    }
                    bad += 1;
                }
            }
        }
        if closer != 0 {
            println!(
                "  {name}: {closer} extended-range channels differ from Apple's GPU with V3D the closer to the exact result"
            );
        }
        check!(
            run,
            bad == 0,
            "{name}: {bad} channels differ from Apple's GPU (worst {worst})"
        );
        if bad == 0 {
            let suffix = if self.changed == 0 {
                "; the draw changes no pixel"
            } else {
                ""
            };
            println!("  {name}: matches Apple's GPU (worst {worst}{suffix})");
            run.passed += 1;
        }
        bad == 0
    }
}
