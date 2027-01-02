//! Compare all written texels or the RGBA32Float output of texture reads.
use super::{Buffer, Case, Section, differences, floats};

impl Case {
    pub(super) fn writes(&self, name: &str, source: &Buffer, reference: &[u8]) -> (usize, f64) {
        let float = self.texture.pixel_format == 125;
        let step = if float { 4 } else { 1 };
        let tolerance = if float { 1e-6 } else { 0. };
        let value = |bytes: &[u8]| {
            if float {
                f64::from(f32::from_ne_bytes(bytes.try_into().unwrap()))
            } else {
                f64::from(bytes[0])
            }
        };
        let mut worst = 0.;
        let mut bad = 0;
        self.rows(|level, row, offset, range| {
            // SAFETY: Only borrow the initialized texels of this row.
            // The synchronous kernel has finished writing the texture.
            let bytes = unsafe { source.range(offset, range.len()) };
            let pairs = bytes
                .chunks_exact(step)
                .zip(reference[range].chunks_exact(step));
            for (i, (actual, expected)) in pairs.enumerate() {
                let (v, a) = (value(actual), value(expected));
                let error = (v - a).abs();
                if error > worst {
                    worst = error;
                }
                if error <= tolerance {
                    continue;
                }
                if bad < 3 {
                    println!(
                        "  {name} level {level} row {row} byte {}: V3D {v}, Apple {a}",
                        i * step
                    );
                }
                bad += 1;
            }
        });
        (bad, worst)
    }

    pub(super) fn reads(
        &self,
        section: &Section<'_>,
        raw: &[u8],
        actual: &[u8],
        reference: &[u8],
    ) -> (usize, f64) {
        let name = String::from_utf8_lossy(raw);
        let function = self.function.to_string_lossy();
        if function.contains("anisoc") || self.sampler.is_some_and(|(_, _, max)| max > 1) {
            // The GPU-specific taps can differ. V3D must be closer to
            // Apple's anisotropic output than to its isotropic twin.
            let iso = section
                .file(raw, b".iso")
                .filter(|v| v.len() == reference.len());
            let (mut ea, mut ei, mut apple) = (0., 0., 0.);
            if let Some(iso) = &iso {
                for ((v, a), i) in floats(actual).zip(floats(reference)).zip(floats(iso)) {
                    ea += (v - a).abs();
                    ei += (v - i).abs();
                    apple += (a - i).abs();
                }
            }
            let n = (reference.len() / 4) as f64;
            println!(
                "  {name}: mean |V3D - Apple anisotropic| {:.4}, |V3D - Apple isotropic| {:.4} (Apple's two differ by {:.4})",
                ea / n,
                ei / n,
                apple / n
            );
            let good = iso.is_some() && ea < ei;
            return (usize::from(!good), 0.);
        }
        let exact =
            function.contains("_read_") || function.contains("_size_") || function == "tt_dread";
        let cube = matches!(self.texture.kind, 5 | 7)
            && self.texture.pixel_format == 70
            && (function.contains("gather") || function.contains("gcube"));
        let mip = self.sampler.is_some_and(|(filters, _, _)| filters[2] != 0);
        let derived = ["_fs_imp", "_fs_bias", "_fs_aniso"]
            .iter()
            .any(|kind| function.contains(kind));
        differences(&name, self.dimensions[0], actual, reference, |a| {
            if exact {
                1e-5 + 1e-5 * a.abs()
            }
            // A corner tap blends the three adjacent cube faces.
            else if cube {
                0.035
            } else {
                // Trilinear filtering combines two bilinear filters and
                // a mip blend. Derivative precision also affects implicit LOD.
                let extra = match (mip, derived) {
                    (false, _) => 0.,
                    (true, true) => 1. / 256.,
                    (true, false) => 1. / 512.,
                };
                4e-3 + 3e-3 * a.abs() + extra
            }
        })
    }
}
