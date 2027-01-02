//! Compare stored samples and their independently captured weighted and
//! resolved pixels. Apple dithers the alpha gradient, so that case uses
//! the covered sample count instead of individual sample positions.
use super::super::super::dump;
use super::{Case, Images, Run, channels, tolerance};

fn float_pixels(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|pixel| pixel.as_slice())
}

fn coverage(samples: &[u8]) -> usize {
    float_pixels(samples)
        .filter(|pixel| {
            let [red, _, blue, _] = channels(125, pixel);
            (red - 0.1).abs() > 0.01 || (blue - 0.3).abs() > 0.01
        })
        .count()
}

fn differences<'a>(
    pairs: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    format: u32,
    mut matches: impl FnMut(f64, f64) -> bool,
    mut location: impl FnMut(usize) -> String,
) -> usize {
    let mut bad = 0;
    for (index, (actual, reference)) in pairs.enumerate() {
        let value = channels(format, actual);
        let apple = channels(format, reference);
        let mut same = true;
        for (v, a) in value.into_iter().zip(apple) {
            let a = f64::from(a);
            same &= matches((f64::from(v) - a).abs(), a);
        }
        if !same {
            if bad < 3 {
                let [r, g, b, a] = value;
                let [rr, rg, rb, ra] = apple;
                println!(
                    "  {}: V3D {r} {g} {b} {a}, Apple {rr} {rg} {rb} {ra}",
                    location(index)
                );
            }
            bad += 1;
        }
    }
    bad
}

impl Case {
    pub(super) fn compare(&self, run: &mut Run, raw: &[u8], images: &Images) -> bool {
        let name = String::from_utf8_lossy(raw);
        let width = self.width as usize;
        let pixels = width * self.height as usize;
        let resolvable = self.format != 125;
        // SAFETY: All three outputs were fully zeroed before the passes,
        // and every draw and readback has completed synchronously.
        let (samples, weighted, resolve) = unsafe {
            (
                images.samples.bytes(),
                images.weighted.bytes(),
                images.resolve.bytes(),
            )
        };
        if self.references.is_some() {
            dump(b"ms", raw, b"ms", samples);
            dump(b"ms", raw, b"rd", weighted);
        }
        if resolvable {
            dump(b"ms", raw, b"res", resolve);
        }
        if self.coverage != 0 {
            let Some((reference, _)) = &self.references else {
                check!(run, false, "{name}: incomplete case");
                return false;
            };
            let actual = coverage(samples);
            let apple = coverage(reference);
            let rel = if apple == 0 {
                1.
            } else {
                actual.abs_diff(apple) as f64 / apple as f64
            };
            println!(
                "  {name}: {actual} covered samples on V3D, {apple} on Apple's GPU ({:.1}%)",
                100. * rel
            );
            let ok = rel <= 0.08;
            check!(
                run,
                ok,
                "{name}: alpha to coverage covers {actual} samples, Apple's GPU {apple}"
            );
            return ok;
        }

        let (mut bad_ms, mut bad_rd, mut bad_res) = (0, 0, 0);
        if let Some((reference, read)) = &self.references {
            let mut worst = 0.;
            bad_ms = differences(
                float_pixels(samples).zip(float_pixels(reference)),
                125,
                |error, a| {
                    let limit = tolerance(self.format, a);
                    if error / limit > worst && error < 0.05 {
                        worst = error / limit;
                    }
                    error <= limit
                },
                |i| {
                    format!(
                        "{name} pixel ({},{}) sample {}",
                        i / 4 % width,
                        i / 4 / width,
                        i % 4
                    )
                },
            );
            // Fixed precision blending on an 8-bit target can round by one LSB.
            let rounding = if self.blend != 0 && self.bpp == 4 {
                1. / 255.
            } else {
                0.
            };
            bad_rd = differences(
                float_pixels(weighted).zip(float_pixels(read)),
                125,
                |error, a| error <= 2e-3 + 2e-3 * a.abs() + rounding,
                |i| format!("{name} ms_fs_read ({},{})", i % width, i / width),
            );
        }
        if resolvable {
            let bpp = self.bpp as usize;
            let rows = resolve
                .chunks_exact(images.resolve_pitch as usize)
                .flat_map(|row| row[..width * bpp].chunks_exact(bpp));
            bad_res = differences(
                rows.zip(self.resolved.chunks_exact(bpp)),
                self.format,
                |error, a| {
                    // The hardware resolve truncates the sample average.
                    let limit = tolerance(self.format, a);
                    error
                        <= if matches!(self.format, 70 | 80) {
                            limit + 1. / 255.
                        } else {
                            2. * limit
                        }
                },
                |i| format!("{name} resolve ({},{})", i % width, i / width),
            );
        }
        // A triangle edge landing exactly on a sample can go either way.
        let ok = bad_ms <= pixels * 4 / 400 && bad_rd <= pixels / 400 && bad_res <= pixels / 400;
        let stored = if self.references.is_some() { pixels } else { 0 };
        let resolved = if resolvable { pixels } else { 0 };
        let suffix = if ok { "" } else { " (too many)" };
        println!(
            "  {name}: {bad_ms} of {} samples, {bad_res} of {resolved} resolved pixels, {bad_rd} of {stored} ms_fs_read pixels differ{suffix}",
            stored * 4
        );
        check!(run, ok, "{name}: differs from Apple's GPU");
        ok
    }
}
