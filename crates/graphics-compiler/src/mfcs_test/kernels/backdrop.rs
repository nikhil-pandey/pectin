//! Core Animation's Kbds and Kbdsd backdrop captures. Keep directory
//! iteration order and the exact inputs from tests/graphics/mfcs/qcbd_pattern.h.
use super::super::{
    constants::{Value, records, resolve, sscanf},
    mfcs::half,
};
use super::{Bindings, CStr, Compute, Run, message, path, read, texture::Image};
use crate::compiler::BUFFERS;
use crate::texture::{SLOTS, Sampler};
use core::ffi::c_char;
use pectin_graphics_layout::image::decode_half;
use std::os::unix::ffi::OsStrExt;

pub(in crate::mfcs_test) fn hash(x: u32, y: u32, c: u32, slot: u32) -> u32 {
    let mut h = x.wrapping_mul(73856093)
        ^ y.wrapping_mul(19349663)
        ^ c.wrapping_mul(83492791)
        ^ (slot + 1).wrapping_mul(2654435761);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    h ^ (h >> 16)
}

fn pattern(image: &mut Image, slot: u32) {
    let mut row = Vec::with_capacity((image.width * image.bpp) as usize);
    for y in 0..image.height {
        row.clear();
        for x in 0..image.width {
            for c in 0..4 {
                let r = hash(x, y, c, slot);
                let value = (r & 0xffff) as f32 * (2. / 65536.) - 0.25;
                match image.format {
                    115 => row.extend_from_slice(&half(value).to_ne_bytes()),
                    125 => row.extend_from_slice(&value.to_ne_bytes()),
                    _ => row.push(r as u8),
                }
            }
        }
        image.write_row(y as usize, &row);
    }
}

#[derive(Default)]
struct Difference {
    bad: usize,
    worst: f32,
}

impl Difference {
    fn compare(&mut self, name: &str, slot: usize, image: &Image, reference: &[u8]) {
        let bpp = image.bpp as usize;
        let width = image.width as usize * bpp;
        let step = if image.format == 115 { 2 } else { 1 };
        for (y, (got, expected)) in image
            .bytes()
            .chunks_exact(image.pitch as usize)
            .zip(reference.chunks_exact(width))
            .enumerate()
        {
            for c in (0..width).step_by(step) {
                let (error, limit) = if image.format == 115 {
                    let read = |row: &[u8]| decode_half(u16::from_ne_bytes([row[c], row[c + 1]]));
                    let (a, b) = (read(got), read(expected));
                    let error = match (a.is_nan(), b.is_nan()) {
                        (false, false) => (a - b).abs(),
                        (true, true) => 0.,
                        _ => 1e9,
                    };
                    (error, (1. + b.abs()) / 128.)
                } else {
                    (f32::from(got[c].abs_diff(expected[c])), 2.)
                };
                if error / limit > self.worst {
                    self.worst = error / limit;
                }
                if error > limit {
                    if self.bad < 6 {
                        println!(
                            "  {name} t{slot} ({},{y}) byte {}: V3D vs Apple differ by {error}",
                            c / bpp,
                            c % bpp
                        );
                    }
                    self.bad += 1;
                }
            }
        }
    }
}

struct Capture {
    function: [u8; 128],
    values: Vec<Value>,
    bindings: Bindings,
    images: [Option<Image>; SLOTS],
    results: [bool; SLOTS],
    grid: [u32; 3],
    local: [u32; 3],
    threads: bool,
    bad: bool,
}

impl Capture {
    fn parse(run: &Run, dir: &CStr, variant: &[u8], description: &[u8]) -> Self {
        let mut capture = Self {
            function: [0; 128],
            values: Vec::new(),
            bindings: Bindings::empty(),
            images: core::array::from_fn(|_| None),
            results: [false; SLOTS],
            grid: [0; 3],
            local: [0; 3],
            threads: false,
            bad: false,
        };
        for record in records::<512>(description) {
            let prefix = record.to_bytes();
            if prefix.starts_with(b"function") {
                // SAFETY: The 128-byte name holds %127s plus NUL.
                unsafe {
                    sscanf(
                        record.as_ptr(),
                        c"function %127s".as_ptr(),
                        capture.function.as_mut_ptr().cast::<c_char>(),
                    )
                };
                continue;
            }
            if let Some(value) = Value::parse(&record) {
                if capture.values.len() < 128 {
                    capture.values.push(value);
                }
                continue;
            }
            let format = if prefix.starts_with(b"buffer") {
                c"buffer %u %u"
            } else if prefix.starts_with(b"texture") {
                c"texture %u %u %u %u %u"
            } else if prefix.starts_with(b"sampler ") {
                c"sampler %u %u %u %u %u %u %u %u"
            } else if prefix.starts_with(b"imageblock") {
                c"imageblock %u %u"
            } else if prefix.starts_with(b"dispatch_threads") {
                c"dispatch_threads %u %u %u %u %u %u"
            } else if prefix.starts_with(b"dispatch") {
                c"dispatch %u %u %u %u %u %u"
            } else if prefix.starts_with(b"result") {
                c"result %u"
            } else {
                continue;
            };
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = [0u32; 8];
            // SAFETY: Every fixed format above uses at most eight unsigned
            // conversions. The eight u32 outputs are live and disjoint.
            let fields = unsafe {
                sscanf(
                    record.as_ptr(),
                    format.as_ptr(),
                    &raw mut a,
                    &raw mut b,
                    &raw mut c,
                    &raw mut d,
                    &raw mut e,
                    &raw mut f,
                    &raw mut g,
                    &raw mut h,
                )
            };
            let slot = a as usize;
            if prefix.starts_with(b"buffer") && fields == 2 && slot < BUFFERS {
                let file = path::<1100>(
                    dir,
                    &[b"qcbd/", variant, format!(".b{slot}").as_bytes()].concat(),
                );
                let Some(data) = read(&file).filter(|v| v.len() == b as usize) else {
                    capture.bad = true;
                    continue;
                };
                let mut buffer = run.buffer(b, c"qcbd_buf").expect("backdrop buffer");
                buffer.write(&data);
                capture.bindings.set_buffer(slot, buffer.binding(0, b));
                buffer.retain();
            } else if prefix.starts_with(b"texture") && fields == 5 && slot < SLOTS {
                if !matches!(d, 70 | 71 | 80 | 81 | 115 | 125) {
                    capture.bad = true;
                    continue;
                }
                let mut image = Image::new(run, b, c, d);
                pattern(&mut image, a);
                capture.bindings.set_texture(slot, image.binding());
                if let Some(previous) = capture.images[slot].replace(image) {
                    previous.retain();
                }
            } else if prefix.starts_with(b"sampler ") {
                if fields < 7 {
                    capture.bad = true;
                } else if slot < SLOTS {
                    capture
                        .bindings
                        .set_sampler(slot, Sampler::capture([b, c, d, e, f, g, h]));
                }
            } else if prefix.starts_with(b"imageblock") && fields == 2 {
                capture.bindings.imageblock(a, b);
            } else if prefix.starts_with(b"dispatch") && fields == 6 {
                capture.grid = [a, b, c];
                capture.local = [d, e, f];
                capture.threads = prefix.starts_with(b"dispatch_threads");
            } else if prefix.starts_with(b"result") && fields == 1 && slot < SLOTS {
                capture.results[slot] = true;
            }
        }
        capture
    }

    fn compare(&self, run: &mut Run, dir: &CStr, variant: &[u8], name: &str) {
        let mut difference = Difference::default();
        for (slot, image) in self.images.iter().enumerate() {
            let Some(image) = image.as_ref().filter(|_| self.results[slot]) else {
                continue;
            };
            let filename = path::<1100>(
                dir,
                &[b"qcbd/", variant, format!(".t{slot}").as_bytes()].concat(),
            );
            let expected = image.width as usize * image.height as usize * image.bpp as usize;
            let Some(reference) = read(&filename).filter(|v| v.len() == expected) else {
                check!(run, false, "{name}: no reference for texture {slot}");
                continue;
            };
            difference.compare(name, slot, image, &reference);
        }
        let Difference { bad, worst } = difference;
        check!(
            run,
            bad == 0,
            "{name}: {bad} values differ from Apple's GPU beyond the tolerance (worst {worst:.2} x tolerance)"
        );
        if bad == 0 {
            println!("  {name}: matches Apple's GPU (worst {worst:.2} x tolerance)");
            run.passed += 1;
        }
    }

    fn execute(&self, run: &mut Run, dir: &CStr, variant: &[u8], name: &str) {
        let function = CStr::from_bytes_until_nul(&self.function).unwrap();
        let filename = path::<1100>(dir, &[b"qcbd/", function.to_bytes(), b".bc"].concat());
        let code = read(&filename);
        let Some(code) = code.filter(|_| !self.bad && self.grid[0] != 0 && self.local[0] != 0)
        else {
            check!(run, false, "{name}: incomplete capture");
            return;
        };
        let mut error = [0; 512];
        let Some(constants) = resolve(&code, self.values.iter(), &mut error) else {
            check!(run, false, "{name}: constants: {}", message(&error));
            return;
        };
        let Some(pipeline) = Compute::raw_constants(function, &code, &constants, &mut error) else {
            check!(
                run,
                false,
                "{name} ({}): {}",
                function.to_string_lossy(),
                message(&error)
            );
            return;
        };
        let groups = if self.threads {
            core::array::from_fn(|i| {
                self.grid[i].wrapping_add(self.local[i]).wrapping_sub(1) / self.local[i]
            })
        } else {
            self.grid
        };
        let grid = self.threads.then_some(self.grid);
        // SAFETY: Each buffer has process lifetime. All captured textures
        // stay live and idle through this synchronous dispatch.
        let ok = unsafe { pipeline.dispatch(&self.bindings, groups, self.local, grid, &mut error) };
        check!(run, ok, "{name}: {}", message(&error));
        if ok && run.hardware {
            self.compare(run, dir, variant, name);
        }
    }
}

pub(super) fn run(run: &mut Run, dir: &CStr) {
    let directory = path::<1024>(dir, b"qcbd");
    let Ok(entries) = std::fs::read_dir(std::ffi::OsStr::from_bytes(directory.to_bytes())) else {
        println!(
            "  (skipping backdrop capture kernels: no {})",
            directory.to_string_lossy()
        );
        return;
    };
    let mut count = 0;
    for entry in entries.map_while(Result::ok) {
        let filename = entry.file_name();
        let Some(variant) = filename
            .as_bytes()
            .strip_suffix(b".txt")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let variant = &variant[..variant.len().min(255)];
        count += 1;
        let name = String::from_utf8_lossy(variant);
        let file = path::<1024>(dir, &[b"qcbd/", variant, b".txt"].concat());
        let Some(description) = read(&file) else {
            check!(run, false, "{name}: cannot read {}", file.to_string_lossy());
            continue;
        };
        let capture = Capture::parse(run, dir, variant, &description);
        capture.execute(run, dir, variant, &name);
        for texture in capture.images.into_iter().flatten() {
            texture.retain();
        }
    }
    check!(
        run,
        count >= 4,
        "backdrop capture kernels: {count} captures in {}",
        directory.to_string_lossy()
    );
}
