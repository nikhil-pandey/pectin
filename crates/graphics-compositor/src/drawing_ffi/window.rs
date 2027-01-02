//! Standalone WindowServer workload. The offline device is shared between the
//! driver's allocation calls and the compositor, just like the hardware client.
mod blur;
mod colors;
mod frame;
mod hdr;
mod offline;
mod picture;
mod reference;
mod sampling;
mod scanout;
mod uploads;

use crate::{entry_ffi, v3d};
use core::ffi::c_void;
use core::ptr;
use pectin_graphics_v3d::compiler::offline_backend;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::{eprintln, println, vec::Vec};

// SAFETY: The remaining draw vectors in test_mfws.c own their allocation device
// and synchronously borrow the connection or the offline log. No call overlaps
// another, and the standalone process owns all mutable fixture state.
unsafe extern "C" {
    fn pectin_window_device() -> *mut c_void;
    fn pectin_window_failures() -> i32;
    fn pectin_window_draws(
        hw: bool,
        conn: u32,
        off: *mut c_void,
        target: *mut c_void,
        tex: *mut c_void,
        mask: *mut c_void,
        expected: *mut u32,
        queued: i32,
    ) -> i32;
}

fn hardware(option: Option<&[u8]>) -> i32 {
    // SAFETY: The process owns the fixture's static device. Only hardware
    // modes use this path and the connection outlives all comparisons.
    unsafe {
        let Some(conn) = v3d::window::hardware(pectin_window_device()) else {
            println!("FAIL setup");
            return 2;
        };
        let gpu = offline::Gpu::hardware(pectin_window_device(), conn);
        match option {
            Some(b"--blur") => gpu.blur_bench(),
            Some(b"--coverage") => gpu.coverage_test(),
            Some(b"--short") => gpu.short_draws(),
            Some(b"--gradient") => gpu.gradient(),
            Some(b"--hdr") => gpu.hdr(),
            _ => gpu.full_draws(std::env::var_os("MFWS_PROBE").is_some()),
        }
    }
}

#[derive(Clone, Copy)]
enum Replay {
    Cold,
    Warm,
}

impl Replay {
    fn passed(self) -> bool {
        let (builds, stored, hits) = v3d::window::shader_cache();
        println!("compositor shaders built {builds}, stored {stored}, read from disk {hits}");
        match self {
            Self::Cold => builds != 0 && builds == stored && hits == 0,
            Self::Warm => builds == 0 && stored == 0 && hits != 0,
        }
    }
}

fn offline(replay: Option<Replay>, directory: Option<CString>) -> i32 {
    let (ops, backend) = offline_backend();
    let cache = directory.as_ref().map_or(ptr::null(), |dir| dir.as_ptr());
    // SAFETY: The two initially unused devices share one process-lifetime
    // backend. The path stays live for installation and all synchronous jobs.
    unsafe {
        if !v3d::initialize(pectin_window_device(), ops, backend)
            || entry_ffi::install(ops, backend, c"out/test/mfws.log".as_ptr(), cache) == 0
        {
            println!("FAIL setup");
            return 2;
        }
        let gpu = offline::Gpu::new(pectin_window_device(), backend);
        if gpu.coverage_test() != 0 || gpu.gradient() != 0 || gpu.hdr() != 0 {
            return 1;
        }
        let alone = v3d::window::submissions(backend);
        let probe = std::env::var_os("MFWS_PROBE").is_some();
        let status = gpu.full_draws(probe);
        if status != 0 || probe {
            return status;
        }
        let total = v3d::window::submissions(backend);
        let batched = total.wrapping_sub(alone);
        println!("offline: {total} CL submit(s) encoded, {batched} of them batched draws");
        let mut failed = !(6..=26).contains(&batched);
        if failed {
            println!("FAIL expected batched jobs across Wave 1-6 targets");
        }
        failed |= !gpu.clear_and_sync();
        failed |= !gpu.mip_levels();
        failed |= !gpu.scanout_copy();
        if !gpu.scanout_conversion() {
            return 1;
        }
        failed |= replay.is_some_and(|mode| !mode.passed());
        if gpu.short_draws() != 0 || gpu.large_uploads() != 0 {
            return 1;
        }
        failed |= pectin_window_failures() != 0;
        if failed {
            println!("FAILED");
        } else {
            println!("PASSED (offline: compile + encode)");
        }
        failed.into()
    }
}

// SAFETY: The graphics runner links this as the executable's only entry point.
#[unsafe(export_name = "main")]
extern "C" fn window_server() -> i32 {
    if !v3d::check_draw_dependencies() {
        eprintln!("FAIL desktop draw dependencies");
        return 1;
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => offline(None, None),
        [flag, rest @ ..] if flag == "--hw" => hardware(rest.first().map(|arg| arg.as_bytes())),
        [flag, directory] => {
            let mode = match flag.as_bytes() {
                b"--cold" => Replay::Cold,
                b"--warm" => Replay::Warm,
                _ => return 2,
            };
            let Ok(directory) = CString::new(directory.as_bytes()) else {
                return 2;
            };
            offline(Some(mode), Some(directory))
        }
        _ => 2,
    }
}
