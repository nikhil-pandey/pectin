//! Recorded draw, depth and barrier cases. The capture list determines
//! case order. A case counts as run only after successful pass completion.
use super::{Run, lines, message, path, read, render, sscanf};
use crate::pass::creation::Descriptor as Pass;
use crate::pass_ffi::DrawState;
use crate::render_ffi::Descriptor;
use core::ffi::CStr;

mod barrier;
mod depth;
mod layers;
mod multisample;
mod vertex;

#[derive(Default)]
struct Totals {
    cases: usize,
    ran: usize,
    same: usize,
}

impl Totals {
    fn matched(&mut self, run: &mut Run, bad: usize) {
        if bad == 0 {
            self.same += 1;
            run.passed += 1;
        }
    }

    fn report(self, run: &Run, label: &str, reference: &str) {
        let suffix = if run.hardware {
            ""
        } else {
            " (their output is compared with --hw)"
        };
        println!(
            "  {label}: {} of {} cases run{suffix}",
            self.ran, self.cases
        );
        if run.hardware {
            println!(
                "  {label}: {} of {} match {reference}",
                self.same, self.cases
            );
        }
    }
}

struct Section<'a> {
    directory: &'a CStr,
    folder: &'a str,
}

impl Section<'_> {
    fn list(&self, label: &str) -> Option<Vec<u8>> {
        let file = path::<1200>(
            self.directory,
            &[self.folder.as_bytes(), b"/cases.txt"].concat(),
        );
        let list = read(&file);
        if list.is_none() {
            println!("  (skipping {label}: no {})", file.to_string_lossy());
        }
        list
    }

    fn file(&self, base: &[u8], suffix: &[u8]) -> Option<Vec<u8>> {
        let file = path::<1200>(
            self.directory,
            &[self.folder.as_bytes(), b"/", base, suffix].concat(),
        );
        read(&file)
    }

    fn description(&self, raw: &[u8]) -> Vec<u8> {
        let mut data = self.file(raw, b".txt").unwrap_or_default();
        data.push(0);
        data
    }
}

fn rgba_difference(
    label: &str,
    expected: &str,
    got: &[u8],
    reference: &[u8],
    width: u32,
    pitch: u32,
    mut ignore: impl FnMut(usize, usize) -> bool,
) -> usize {
    let mut bad = 0;
    for (y, (output, row)) in got
        .chunks_exact(pitch as usize)
        .zip(reference.chunks_exact(width as usize * 4))
        .enumerate()
    {
        for (x, (&actual, &apple)) in output
            .as_chunks::<4>()
            .0
            .iter()
            .zip(row.as_chunks::<4>().0)
            .enumerate()
        {
            if actual
                .into_iter()
                .zip(apple)
                .any(|(a, b)| a.abs_diff(b) > 1)
                && !ignore(x, y)
            {
                if bad < 3 {
                    let [r, g, b, a] = actual;
                    let [rr, rg, rb, ra] = apple;
                    println!(
                        "  {label} ({x},{y}): V3D {r} {g} {b} {a}, {expected} {rr} {rg} {rb} {ra}"
                    );
                }
                bad += 1;
            }
        }
    }
    bad
}

fn channels(format: u32, pixel: &[u8]) -> [f32; 4] {
    match format {
        80 => [2, 1, 0, 3].map(|i| f32::from(pixel[i]) / 255.),
        115 => core::array::from_fn(|i| {
            let bytes = pixel.as_chunks::<2>().0[i];
            pectin_graphics_layout::image::decode_half(u16::from_le_bytes(bytes))
        }),
        125 => core::array::from_fn(|i| f32::from_ne_bytes(pixel.as_chunks::<4>().0[i])),
        _ => core::array::from_fn(|i| f32::from(pixel[i]) / 255.),
    }
}

fn tolerance(format: u32, reference: f64) -> f64 {
    match format {
        125 => 2e-4 + 1e-5 * reference.abs(),
        115 => 2e-3 * (1. + reference.abs()),
        _ => 1.01 / 255.,
    }
}

pub(super) fn run(run: &mut Run, directory: &CStr) {
    let section = |folder| Section { directory, folder };
    multisample::run(run, section("ms"));
    layers::run(run, section("lay"), true);
    layers::run(run, section("pt"), false);
    depth::run(run, section("dep"));
    vertex::strides(run, section("vst"));
    vertex::points(run, section("pa"), "private arrays");
    vertex::points(run, section("fm"), "fast math infinities and NaNs");
    barrier::run(run, section("bar"));
}
