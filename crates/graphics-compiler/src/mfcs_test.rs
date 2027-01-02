//! Standalone AIR workload from tests/graphics/test_mfcs.c. The executable
//! encodes offline unless --hw explicitly selects the V3D user client.
#![allow(
    unsafe_code,
    reason = "Process-lifetime graphics device and synchronous native compiler descriptors"
)]

macro_rules! check {
    ($run:expr, $ok:expr, $($reason:tt)+) => {
        if !$ok {
            println!("FAIL {}:{}: {}", file!(), line!(), format_args!($($reason)+));
            $run.failed += 1;
        }
    };
}

mod application;
mod blit;
mod compute;
mod constants;
mod depth;
mod device;
mod embedded;
mod geometry;
mod kernels;
mod linked;
mod mip;
mod render;
mod textures;
mod threadgroup;
mod tile;

use core::ffi::{CStr, c_char, c_int, c_void};
use pectin_graphics_v3d::compiler::mfcs;
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

type Ptr = *mut c_void;
type Error = [u8; 512];

struct Run {
    device: Ptr,
    backend: Ptr,
    hardware: bool,
    passed: i32,
    failed: i32,
}

fn message(error: &[u8]) -> std::borrow::Cow<'_, str> {
    CStr::from_bytes_until_nul(error)
        .expect("compiler diagnostic")
        .to_string_lossy()
}

fn read(path: &CStr) -> Option<Vec<u8>> {
    std::fs::read(Path::new(OsStr::from_bytes(path.to_bytes()))).ok()
}

// Capture lists are read as C strings and tokenized with strtok_r.
fn lines(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    list.split(|&b| b == 0)
        .next()
        .unwrap()
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
}

// SAFETY: Every caller passes a terminated capture record, a constant
// format and writable typed destinations for all conversion specifiers.
unsafe extern "C" {
    fn sscanf(text: *const c_char, format: *const c_char, ...) -> c_int;
}

// Match each fixed-size fgets call, including a retained newline and
// separate reads of overlong lines. Scanning stops at the first NUL.
fn records<const N: usize>(data: &[u8]) -> impl Iterator<Item = CString> {
    data.split_inclusive(|&b| b == b'\n')
        .flat_map(|line| line.chunks(N - 1))
        .map(|line| CString::new(line.split(|&b| b == 0).next().unwrap()).unwrap())
}

// Use the same LP64 time.h layout and CLOCK_MONOTONIC selector as the
// V3D user client. CLOCK_UPTIME_RAW has different sleep accounting.
fn monotonic() -> [i64; 2] {
    // SAFETY: The native adapter supplies the immutable clock identifier.
    unsafe extern "C" {
        static pectin_v3d_monotonic: c_int;
        fn clock_gettime(clock: c_int, ts: *mut [i64; 2]) -> c_int;
    }
    let mut ts = [0; 2];
    // SAFETY: Darwin and the host expose two longs in a timespec.
    unsafe { clock_gettime(pectin_v3d_monotonic, &raw mut ts) };
    ts
}

fn now_us() -> u64 {
    let [sec, nsec] = monotonic();
    sec as u64 * 1_000_000 + nsec as u64 / 1_000
}

// MFCS_DUMP_DIR compares raw V3D output offline. Keep the original
// pitched rows and ignore an unavailable diagnostic destination.
fn dump(section: &[u8], name: &[u8], output: &[u8], bytes: &[u8]) {
    let Some(dir) = std::env::var_os("MFCS_DUMP_DIR") else {
        return;
    };
    if dir.is_empty() || bytes.is_empty() {
        return;
    }
    let mut file = [dir.as_bytes(), b"/", section, b".", name, b".", output].concat();
    file.truncate(1399);
    let _ = std::fs::write(OsStr::from_bytes(&file), bytes);
}

// Match the fixed path buffers in the capture readers, including truncation
// by byte count. Paths and the command line need not be UTF-8.
fn path<const N: usize>(directory: &CStr, suffix: &[u8]) -> CString {
    let mut path = directory.to_bytes().to_vec();
    path.push(b'/');
    path.extend_from_slice(suffix);
    path.truncate(N - 1);
    CString::new(path).expect("capture path")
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

    fn module(&self, run: &mut Run, function: &[u8]) -> Option<Vec<u8>> {
        let file = path::<1200>(
            self.directory,
            &[self.folder.as_bytes(), b"/", function, b".bc"].concat(),
        );
        let code = read(&file);
        check!(run, code.is_some(), "no {}", file.to_string_lossy());
        code
    }

    fn description(&self, raw: &[u8]) -> Vec<u8> {
        let mut data = self.file(raw, b".txt").unwrap_or_default();
        data.push(0);
        data
    }
}

// SAFETY: These unported cases retain their original synchronous C entry
// points. Only the main thread calls them. They borrow the directory
// for the invocation and report their combined totals once.
unsafe extern "C" {
    fn test_ws_storm(directory: *const c_char);
    fn pectin_mfcs_render_cases(directory: *const c_char, passed: &mut c_int, failed: &mut c_int);
}

fn main(args: &[&CStr]) -> c_int {
    let mut hardware = false;
    let mut cache = None;
    let mut remaining = args;
    loop {
        match remaining {
            [flag, rest @ ..] if *flag == c"--hw" => {
                hardware = true;
                remaining = rest;
            }
            [flag, directory, rest @ ..] if *flag == c"--cache" => {
                cache = Some(*directory);
                remaining = rest;
            }
            _ => break,
        }
    }
    let directory = remaining.first().copied().unwrap_or(c"out/test/mfcs");
    let extra = remaining.get(1).copied();
    let Some(mut run) = Run::open(hardware, cache) else {
        return 1;
    };
    match directory.to_bytes() {
        b"--rg16" => return render::rg16(&run),
        b"--ci-replay" => return extra.map_or(2, |dir| kernels::replay(&run, dir)),
        b"--rp-all" => return application::run(extra.unwrap_or(c"."), true),
        b"--rp" => return extra.map_or(2, |dir| application::run(dir, false)),
        _ => {}
    }
    let filename = path::<1024>(directory, b"mfcs_kernels.air");
    let Some(air) = read(&filename) else {
        println!("FAIL: cannot read {}", filename.to_string_lossy());
        return 1;
    };

    // The compile-thread limit must be set before any of the other cases
    // can start workers.
    // SAFETY: The main thread exclusively owns the initialized fixture.
    unsafe { test_ws_storm(directory.as_ptr()) };
    kernels::run(&mut run, directory, &air);
    mip::generate(&mut run, directory);
    blit::fill(&mut run);
    blit::copy(&mut run);
    tile::run(&mut run, directory);
    constants::run(&mut run, directory);
    let (mut passed, mut failed) = (0, 0);
    // SAFETY: Both totals are disjoint and all directory bytes stay live.
    unsafe { pectin_mfcs_render_cases(directory.as_ptr(), &mut passed, &mut failed) };
    textures::run(&mut run, directory);
    threadgroup::run(&mut run, directory);
    geometry::run(&mut run, directory);
    depth::run(&mut run, directory);
    linked::functions(&mut run, directory);
    linked::quad_map(&mut run, directory);
    drop(air);
    run.passed += passed;
    run.failed += failed;
    let status = if run.failed == 0 { "PASSED" } else { "FAILED" };
    if hardware {
        println!(
            "{status}: {} failure(s), {} checked case(s) passed on V3D",
            run.failed, run.passed
        );
    } else {
        // SAFETY: No further submissions use the compiler's offline backend.
        let jobs = unsafe { mfcs::compute_count(run.backend) };
        println!(
            "{status}: {} failure(s); {jobs} CSD job(s) encoded offline (nothing executed)",
            run.failed
        );
    }
    c_int::from(run.failed != 0)
}

// SAFETY: The standalone workload provides the sole process entry point.
// The platform supplies argc NUL-terminated arguments valid until exit.
#[unsafe(export_name = "main")]
unsafe extern "C" fn entry(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: Only read the initialized prefix and skip the executable name.
    let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
    let args: Vec<_> = args
        .iter()
        .skip(1)
        .map(|&arg| {
            // SAFETY: Each argument ends in a NUL and outlives the workload.
            unsafe { CStr::from_ptr(arg) }
        })
        .collect();
    main(&args)
}
