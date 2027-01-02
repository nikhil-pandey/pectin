//! Replay generateMipmapsForTexture: captures. Each view borrows one
//! level of the same BO. The previous level is the input to the next.
use super::{Run, compute::Compute, dump, embedded, message, path, read};
use crate::compiler_ffi::Bindings;
use crate::pass::Texture;
use crate::texture::Sampler;
use core::ffi::{CStr, c_char, c_int};
use pectin_graphics_layout::image::decode_half;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

struct Case {
    format: u32,
    bytes: u32,
    volume: bool,
    levels: Vec<Level>,
    total: u32,
}

struct Level {
    dimensions: [u32; 3],
    pitch: u32,
    offset: u32,
}

impl Level {
    fn rows(&self) -> u32 {
        self.dimensions[1] * self.dimensions[2]
    }

    fn packed_bytes(&self, bytes: u32) -> usize {
        self.dimensions[0] as usize * self.rows() as usize * bytes as usize
    }

    fn texture(&self, (handle, va): (u32, u32), case: &Case) -> Texture {
        let [width, height, depth] = self.dimensions;
        Texture {
            handle,
            va,
            offset: self.offset,
            width,
            height,
            pitch: self.pitch,
            pixel_format: case.format,
            kind: if case.volume { 4 } else { 0 },
            layers: if case.volume { depth } else { 0 },
            ..Texture::default()
        }
    }
}

fn component(pf: u32, pixel: &[u8], c: usize) -> f32 {
    match pf {
        90 => {
            let value = u32::from_ne_bytes(pixel.try_into().unwrap());
            let mask = if c == 3 { 3 } else { 1023 };
            ((value >> (10 * c)) & mask) as f32
        }
        110 => f32::from(u16::from_ne_bytes(pixel.as_chunks::<2>().0[c])),
        25 | 115 => decode_half(u16::from_ne_bytes(pixel.as_chunks::<2>().0[c])),
        55 | 125 => f32::from_ne_bytes(pixel.as_chunks::<4>().0[c]),
        _ => f32::from(pixel[c]),
    }
}

#[derive(Default)]
struct Difference {
    bad: u32,
    worst: f32,
}

impl Difference {
    fn compare(&mut self, case: &Case, name: &str, index: usize, got: &[u8], expected: &[u8]) {
        let level = &case.levels[index];
        let bytes = case.bytes as usize;
        let row = level.dimensions[0] as usize * bytes;
        let channels = match case.format {
            25 | 55 => 1,
            90 | 110 | 115 | 125 => 4,
            _ => bytes,
        };
        for (y, (output, reference)) in got
            .chunks_exact(level.pitch as usize)
            .zip(expected.chunks_exact(row))
            .enumerate()
        {
            for (x, (v3d, apple)) in output
                .chunks_exact(bytes)
                .zip(reference.chunks_exact(bytes))
                .enumerate()
            {
                for c in 0..channels {
                    let a = component(case.format, v3d, c);
                    let b = component(case.format, apple, c);
                    // Apple filters with 1/256 weights. The kernel uses fp32
                    // and carries the accumulated error into each new level.
                    let limit = match case.format {
                        90 if c == 3 => 1.,
                        90 => 4.,
                        110 => 160.,
                        25 | 55 | 115 | 125 => 4e-3 * (1. + b.abs()),
                        _ => 3.,
                    };
                    let error = if a.is_nan() { 1e9 } else { (a - b).abs() };
                    if error / limit > self.worst {
                        self.worst = error / limit;
                    }
                    if error > limit {
                        if self.bad < 6 {
                            println!("  {name} level {index} ({x},{y}).{c}: V3D {a}, Apple {b}");
                        }
                        self.bad += 1;
                    }
                }
            }
        }
    }
}

impl Case {
    fn parse(mut contents: Vec<u8>, volume: bool) -> Option<Self> {
        // SAFETY: libc's sscanf accepts a terminated input and fixed format.
        unsafe extern "C" {
            fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
        }
        contents.push(0);
        let (mut pf, mut w, mut h, mut d, mut count) = (0u32, 0u32, 0u32, 1u32, 0u32);
        // SAFETY: Supply one exclusive u32 for every %u. The 2D record
        // leaves the default depth of one unchanged.
        let got = unsafe {
            if volume {
                sscanf(
                    contents.as_ptr().cast(),
                    c"texture3d %u %u %u %u %u".as_ptr(),
                    &raw mut pf,
                    &raw mut w,
                    &raw mut h,
                    &raw mut d,
                    &raw mut count,
                ) == 5
            } else {
                sscanf(
                    contents.as_ptr().cast(),
                    c"texture %u %u %u %u".as_ptr(),
                    &raw mut pf,
                    &raw mut w,
                    &raw mut h,
                    &raw mut count,
                ) == 4
            }
        };
        if !got || w == 0 || h == 0 || d == 0 || !(2..=15).contains(&count) {
            return None;
        }
        let bytes = match pf {
            10 => 1,
            25 | 30 => 2,
            110 | 115 => 8,
            125 => 16,
            55 | 70 | 71 | 80 | 81 | 90 => 4,
            _ => return None,
        };
        let mut levels = Vec::new();
        let mut total = 0;
        for index in 0..count {
            let dimensions = [w, h, d].map(|v| (v >> index).max(1));
            let pitch = (dimensions[0] * bytes + 63) & !63;
            let level = Level {
                dimensions,
                pitch,
                offset: total,
            };
            total += (pitch * level.rows() + 255) & !255;
            levels.push(level);
        }
        Some(Self {
            format: pf,
            bytes,
            volume,
            levels,
            total,
        })
    }

    fn execute(&self, run: &mut Run, pipeline: &Compute, directory: &CStr, raw: &[u8]) {
        let label = if self.volume {
            c"mip3d_tex"
        } else {
            c"mip_tex"
        };
        let mut bo = run.buffer(self.total, label).expect("mip texture");
        bo.fill(0);
        self.levels(run, pipeline, directory, raw, &mut bo);
        // Only the 3D workload released each allocation. Preserve the
        // 2D captures' BO residency and subsequent handle sequence.
        if !self.volume {
            bo.retain();
        }
    }

    fn levels(
        &self,
        run: &mut Run,
        pipeline: &Compute,
        directory: &CStr,
        raw: &[u8],
        bo: &mut super::device::Buffer,
    ) {
        let name = String::from_utf8_lossy(raw);
        let capture = |index: usize| {
            let suffix = format!(".l{index}");
            read(&path::<1100>(
                directory,
                &[b"mip/", raw, suffix.as_bytes()].concat(),
            ))
            .filter(|b| b.len() == self.levels[index].packed_bytes(self.bytes))
        };
        let Some(first) = capture(0) else {
            check!(run, false, "{name}: no level 0 contents");
            return;
        };
        let level = &self.levels[0];
        let row = (level.dimensions[0] * self.bytes) as usize;
        for (y, data) in first.chunks_exact(row).enumerate() {
            bo.write_at(y * level.pitch as usize, data);
        }
        drop(first);
        let mut bindings = Bindings::empty();
        bindings.set_sampler(0, Sampler::fixture(true, true, [0; 3], true));
        let mut error = [0; 512];
        let local = if self.volume { [4; 3] } else { [8, 8, 1] };
        for index in 1..self.levels.len() {
            let input = &self.levels[index - 1];
            let output = &self.levels[index];
            bindings.set_texture(0, input.texture(bo.address(), self));
            bindings.set_texture(1, output.texture(bo.address(), self));
            let grid = output.dimensions;
            let groups = core::array::from_fn(|i| grid[i].div_ceil(local[i]));
            // SAFETY: Both nonoverlapping views lie in one live allocation.
            // Each dispatch finishes before the next reads its destination.
            let ok = unsafe { pipeline.dispatch(&bindings, groups, local, Some(grid), &mut error) };
            check!(run, ok, "{name} level {index}: {}", message(&error));
            if !ok {
                return;
            }
        }
        if !run.hardware {
            return;
        }
        // SAFETY: The full allocation was cleared at setup and every
        // generated level is now idle, including all of its padded rows.
        let output = unsafe { bo.bytes() };
        let mut differences = Difference::default();
        for (index, level) in self.levels.iter().enumerate().skip(1) {
            let Some(reference) = capture(index) else {
                check!(run, false, "{name}: no reference for level {index}");
                continue;
            };
            let offset = level.offset as usize;
            let bytes = level.pitch as usize * level.rows() as usize;
            let data = &output[offset..offset + bytes];
            differences.compare(self, &name, index, data, &reference);
            if !self.volume {
                dump(b"mip", raw, format!("l{index}").as_bytes(), data);
            }
        }
        let Difference { bad, worst } = differences;
        check!(
            run,
            bad == 0,
            "{name}: {bad} values differ from Apple's generateMipmapsForTexture: beyond the tolerance (worst {worst:.2} x)"
        );
        if bad == 0 {
            println!(
                "  {name}: {} levels match Apple's GPU (worst {worst:.2} x tolerance)",
                self.levels.len() - 1
            );
            run.passed += 1;
        }
    }
}

pub(super) fn generate(run: &mut Run, directory: &CStr) {
    let folder = path::<1024>(directory, b"mip");
    let Ok(entries) = std::fs::read_dir(OsStr::from_bytes(folder.to_bytes())) else {
        println!(
            "  (skipping generateMipmapsForTexture: no {})",
            folder.to_string_lossy()
        );
        return;
    };
    let two = Compute::make(run, embedded::mip());
    Compute::set_exact(two.as_ref(), 1);
    let three = Compute::make(run, embedded::mip3d());
    let ready = two.is_some() && three.is_some();
    let mut counts = [0, 0];
    if let (Some(two), Some(three)) = (&two, &three) {
        for entry in entries.map_while(Result::ok) {
            let filename = entry.file_name();
            let Some(raw) = filename.as_bytes().strip_suffix(b".txt") else {
                continue;
            };
            if raw.is_empty() {
                continue;
            }
            let raw = &raw[..raw.len().min(255)];
            let volume = raw.starts_with(b"3d_");
            let pipeline = if volume { three } else { two };
            let desc = path::<1100>(directory, &[b"mip/", raw, b".txt"].concat());
            if let Some(case) = read(&desc).and_then(|bytes| Case::parse(bytes, volume)) {
                case.execute(run, pipeline, directory, raw);
            } else {
                check!(
                    run,
                    false,
                    "{}: bad case file",
                    String::from_utf8_lossy(raw)
                );
            }
            counts[usize::from(volume)] += 1;
        }
    }
    drop(two);
    drop(three);
    let [n, n3] = counts;
    check!(
        run,
        !ready || (n >= 12 && n3 >= 12),
        "generateMipmapsForTexture: {n} 2D and {n3} 3D cases in {}",
        folder.to_string_lossy()
    );
    let suffix = if run.hardware {
        ""
    } else {
        " (their levels are compared with --hw)"
    };
    println!("  generateMipmapsForTexture: {n} 2D and {n3} 3D cases run{suffix}");
}
