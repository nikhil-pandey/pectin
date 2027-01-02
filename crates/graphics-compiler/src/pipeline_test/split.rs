//! Offline split-pass captures from tests/graphics/test_mfrp_split.c at
//! 0a6d2191. Preserve the command and validation files for each submission.
use super::{
    Descriptor, Fixture, Pass, argument_buffer::pectin_fixture_stages, diagnostic, mfrp_pass_begin,
    mfrp_pass_end, mfrp_pipeline_create, mfrp_pipeline_destroy, offline_backend,
};
use crate::compiler::BUFFERS;
use crate::pass::Texture;
use crate::pass_ffi::{Buffer, FixtureInput, fixture_draw};
use core::ffi::{c_int, c_void};
use core::ptr;
use pectin_graphics_v3d::compiler::capture;
use std::ffi::{CString, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

// SAFETY: The adapter samples the live job count and optional depth stride
// before mfrp_pass_end consumes the recording.
unsafe extern "C" {
    fn pectin_split_job_count(pass: *mut c_void, depth_stride: *mut u32) -> u32;
}

struct Shader {
    name: CString,
    bytes: Vec<u8>,
}

impl Shader {
    fn read(dir: &Path, prefix: &str, name: &str) -> io::Result<Self> {
        let bytes = fs::read(dir.join(format!("{prefix}{name}.bc")))?;
        Ok(Self {
            name: CString::new(name)?,
            bytes,
        })
    }
}

struct Case {
    vertex: Shader,
    fragment: Shader,
    color: Option<[u8; 7]>,
    layered: bool,
}

fn color(words: &[&str]) -> Option<[u8; 7]> {
    let [
        "color0",
        "fmt",
        format,
        "blend",
        enabled,
        "rgb",
        sr,
        dr,
        "op",
        rgb,
        "a",
        sa,
        da,
        "op",
        alpha,
        "mask",
        mask,
        ..,
    ] = words
    else {
        return None;
    };
    // Validate the captured fields, then force RGBA16F and all four channels
    // as in the original 64x64 stencil workload.
    format.parse::<u32>().ok()?;
    mask.parse::<u32>().ok()?;
    let mut values = [0; 7];
    for (value, word) in values.iter_mut().zip([enabled, sr, dr, rgb, sa, da, alpha]) {
        *value = word.parse::<u32>().ok()? as u8;
    }
    Some(values)
}

impl Case {
    fn layered(dir: &Path) -> io::Result<Self> {
        Ok(Self {
            vertex: Shader::read(dir, "", "lay_vs")?,
            fragment: Shader::read(dir, "", "lay_fs")?,
            color: None,
            layered: true,
        })
    }

    fn stencil(dir: &Path, number: u32) -> io::Result<Self> {
        let prefix = format!("p{number:03}");
        let input = fs::read_to_string(dir.join(format!("{prefix}.txt")))?;
        let (mut vertex, mut fragment, mut target) = ("", "", None);
        for line in input.lines() {
            let words: Vec<_> = line.split_ascii_whitespace().collect();
            match words.as_slice() {
                ["vertex", name, ..] => vertex = name,
                ["fragment", name, ..] => fragment = name,
                fields => {
                    if let Some(blend) = color(fields) {
                        target = Some(blend);
                    }
                }
            }
        }
        Ok(Self {
            vertex: Shader::read(dir, &format!("{prefix}_vs_"), vertex)?,
            fragment: Shader::read(dir, &format!("{prefix}_fs_"), fragment)?,
            color: target,
            layered: false,
        })
    }

    fn run(&self, fixture: &Fixture, out: &Path) -> bool {
        let vertex = self.vertex.name.to_string_lossy();
        let fragment = self.fragment.name.to_string_lossy();
        let mut desc = Descriptor::target_fixture(
            &self.vertex.bytes,
            &self.vertex.name,
            &self.fragment.name,
            if self.layered { 70 } else { 115 },
            None,
        );
        desc.split_fragment(&self.fragment.bytes);
        desc.state.split_target(self.layered, self.color);
        let mut error = [0; 512];
        // SAFETY: Both modules, names and the offline device stay live until
        // the synchronous pipeline and all of its passes have been retired.
        let pipeline = unsafe { mfrp_pipeline_create(&desc, error.as_mut_ptr(), error.len()) };
        if pipeline.is_null() {
            eprintln!(
                "FAIL pipeline {vertex} + {fragment}: {}",
                diagnostic(&error)
            );
            return false;
        }
        let masks = if self.layered {
            [1, 0]
        } else {
            let (mut vs, mut fs) = (ptr::null(), ptr::null());
            let (mut textures, mut samplers) = (0, 0);
            // SAFETY: Creation published both stages. Copy their masks before
            // releasing the pipeline, with no borrows held across a draw.
            let [v, f] = unsafe {
                pectin_fixture_stages(pipeline, &mut vs, &mut fs, &mut textures, &mut samplers);
                [(*vs).buffer_mask(), (*fs).buffer_mask()]
            };
            println!(
                "pipeline {vertex} + {fragment}: vertex buffers 0x{v:x}, fragment buffers 0x{f:x}, fragment textures 0x{textures:x}"
            );
            [v, f]
        };
        let (handle, va, _) = if self.layered {
            fixture.buffer(64 * 64 * 4 * 3, c"rt layers")
        } else {
            fixture.buffer(64 * 64 * 8, c"rt")
        };
        let desc = Pass::split_fixture(handle, va, self.layered);
        // SAFETY: This client owns the device and offline log, including
        // the BOs used by the pass. No concurrent submission is possible.
        let pass = unsafe {
            capture::begin(fixture.device.as_ptr(), fixture.backend, out.to_path_buf());
            mfrp_pass_begin(&desc, error.as_mut_ptr(), error.len())
        };
        if pass.is_null() {
            eprintln!("FAIL pass: {}", diagnostic(&error));
            // SAFETY: No work was recorded and all borrowed storage is live.
            unsafe {
                capture::finish();
                mfrp_pipeline_destroy(pipeline);
            }
            return false;
        }
        let textures = (!self.layered).then(|| {
            core::array::from_fn(|_| {
                let (handle, va, _) = fixture.buffer(32 * 32 * 8, c"client texture");
                Texture {
                    handle,
                    va,
                    width: 32,
                    height: 32,
                    pitch: 32 * 8,
                    pixel_format: 115,
                    ..Texture::default()
                }
            })
        });
        let draws = if self.layered { 96 } else { 48 };
        let mut drawn = 0;
        let mut failures = 0;
        for index in 0..draws {
            let mut buffers = Vec::new();
            for (stage, mask) in masks.iter().enumerate() {
                for slot in 0..BUFFERS {
                    if mask & (1 << slot) != 0 {
                        let binding = Buffer::binding(fixture.buffer(4096, c"client buffer"));
                        buffers.push((stage, slot, binding));
                    }
                }
            }
            let inputs = FixtureInput::Split {
                buffers,
                textures: textures.as_ref(),
            };
            // SAFETY: Keep every client buffer and the four shared textures
            // alive through pass completion. The viewport covers the target.
            let ok = unsafe {
                fixture_draw(
                    pass,
                    pipeline,
                    inputs,
                    [0., 0., 64., 64., 0., 1.],
                    &mut error,
                )
            };
            if !ok {
                eprintln!("FAIL draw {index}: {}", diagnostic(&error));
                failures += 1;
                break;
            }
            drawn += 1;
        }
        let mut stride = 0;
        let depth = if self.layered {
            &raw mut stride
        } else {
            ptr::null_mut()
        };
        let mut us = 0;
        // SAFETY: Read private fields before consuming the pass. The final
        // submission completes synchronously before capture releases the log.
        let (jobs, ok, captured) = unsafe {
            let jobs = pectin_split_job_count(pass, depth);
            let ok = mfrp_pass_end(pass, &mut us, error.as_mut_ptr(), error.len());
            let captured = capture::finish();
            mfrp_pipeline_destroy(pipeline);
            (jobs, ok, captured)
        };
        if ok == 0 {
            eprintln!("FAIL pass end: {}", diagnostic(&error));
            failures += 1;
        }
        if drawn != draws {
            eprintln!("FAIL encoded {drawn} of {draws} draws");
            failures += 1;
        }
        failures += self.validate(out, drawn, jobs, stride, captured);
        let status = if failures == 0 { "PASSED" } else { "FAILED" };
        println!("{status}: {failures} failure(s)");
        failures == 0
    }

    fn validate(
        &self,
        out: &Path,
        drawn: u32,
        jobs: u32,
        stride: u32,
        results: capture::Results,
    ) -> u32 {
        let mut failures = 0;
        macro_rules! check {
            ($condition:expr, $($arg:tt)*) => {
                if !$condition {
                    eprintln!("FAIL {}", format_args!($($arg)*));
                    failures += 1;
                }
            };
        }
        let submissions = results.submissions;
        let (label, load, store) = if self.layered {
            println!(
                "layered: {drawn} draws in {jobs} jobs, depth carried {stride} bytes per layer; {submissions} CL submissions"
            );
            ("Z", "Buffer to Load: 9 ", "Buffer to Store: 9 ")
        } else {
            println!(
                "{drawn} draws in {jobs} jobs; {submissions} CL submissions, {} TFU copies",
                results.copies
            );
            ("Z/S", "Buffer to Load: 10", "Buffer to Store: 10")
        };
        check!(
            jobs >= 2 && submissions == jobs && (!self.layered || stride != 0),
            "the pass must run as several jobs ({jobs} jobs, {submissions} submissions)"
        );
        let mut total = 0;
        for (j, job) in results.records.iter().enumerate() {
            let bytes = fs::read(out.join(format!("job{j}.clif"))).unwrap_or_default();
            let text = bytes.split(|&b| b == 0).next().unwrap_or_default();
            let count = |needle: &str| {
                text.windows(needle.len())
                    .filter(|w| *w == needle.as_bytes())
                    .count()
            };
            let colors = count("Buffer to Load: 0 ");
            let loads = count(load);
            let stores = count(store);
            println!(
                "job {j}: {} BOs, {} draws, {} validation errors, colour loads {colors}, {label} loads {loads}, {label} stores {stores}",
                job.buffers, job.draws, job.errors
            );
            total += job.draws;
            if !self.layered {
                check!(
                    job.buffers <= capture::MAX_BUFFERS,
                    "job {j}: {} BOs",
                    job.buffers
                );
            }
            check!(
                job.errors == 0,
                "job {j} validates (see {}/job{j}_validate.txt)",
                out.display()
            );
            let expected = |n: usize, active: bool| {
                if !active {
                    n == 0
                } else if self.layered {
                    n == 3
                } else {
                    n > 0
                }
            };
            check!(
                expected(loads, j != 0) && expected(colors, j != 0),
                "job {j}: unexpected colour or {label} load count"
            );
            check!(
                expected(stores, j + 1 < results.attempted),
                "job {j}: unexpected {label} store count"
            );
        }
        check!(
            total == drawn,
            "{total} of {drawn} draws in the submitted jobs"
        );
        failures
    }
}

fn number(arg: &OsString) -> u32 {
    // Preserve atoi's decimal prefix, including leading whitespace and sign.
    let raw = arg.as_bytes().trim_ascii_start();
    let (negative, digits) = match raw {
        [b'-', tail @ ..] => (true, tail),
        [b'+', tail @ ..] => (false, tail),
        _ => (false, raw),
    };
    let n = digits
        .iter()
        .take_while(|d| d.is_ascii_digit())
        .fold(0u32, |value, digit| {
            value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'))
        });
    if negative { n.wrapping_neg() } else { n }
}

pub(super) fn main() -> c_int {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: test_mfrp_split CASEDIR N OUTDIR | --layered LAYDIR OUTDIR");
        return 2;
    }
    let Some(fixture) = Fixture::initialize(offline_backend()) else {
        eprintln!("offline back end failed");
        return 1;
    };
    let case = if args.len() == 3 && args[0] == "--layered" {
        Case::layered(Path::new(&args[1]))
    } else {
        Case::stencil(Path::new(&args[0]), number(&args[1]))
    };
    match case {
        Ok(input) => c_int::from(!input.run(&fixture, &PathBuf::from(&args[2]))),
        Err(error) => {
            eprintln!("cannot read split pass capture: {error}");
            1
        }
    }
}
