//! Standalone WindowServer workload. The offline device is shared between the
//! driver's allocation calls and the compositor, just like the hardware client.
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
    fn pectin_window_blur_bench(conn: u32) -> i32;
    fn pectin_window_coverage_test(conn: u32, hw: i32) -> i32;
    fn pectin_window_short_draws(conn: u32, hw: i32) -> i32;
    fn pectin_window_gradient_program(conn: u32, hw: i32) -> i32;
    fn pectin_window_hdr_window(conn: u32, hw: i32) -> i32;
    fn pectin_window_ten_bit_image(conn: u32, hw: i32) -> i32;
    fn pectin_window_hdr10_display(conn: u32, hw: i32) -> i32;
    fn pectin_window_tinted_display(conn: u32, hw: i32) -> i32;
    fn pectin_window_draws(hw: bool, conn: u32, off: *mut c_void, complete: *mut bool) -> i32;
    fn pectin_window_test_clearfold_synctrack(conn: u32, off: *mut c_void);
    fn pectin_window_test_mip_levels(conn: u32, off: *mut c_void);
    fn pectin_window_test_scanout_copy(conn: u32, off: *mut c_void);
    fn pectin_window_test_scanout_conversion(conn: u32, off: *mut c_void) -> i32;
    fn pectin_window_large_uploads(conn: u32, off: *const c_void) -> i32;
}

fn hdr(conn: u32, hw: i32) -> bool {
    // SAFETY: The allocation device and matching backend remain live throughout.
    unsafe {
        pectin_window_hdr_window(conn, hw) != 0
            || pectin_window_ten_bit_image(conn, hw) != 0
            || pectin_window_hdr10_display(conn, hw) != 0
            || pectin_window_tinted_display(conn, hw) != 0
    }
}

fn hardware(option: Option<&[u8]>) -> i32 {
    // SAFETY: The process owns the fixture's static device. Only hardware
    // modes use this path and the connection outlives all comparisons.
    unsafe {
        let Some(conn) = v3d::window::hardware(pectin_window_device()) else {
            println!("FAIL setup");
            return 2;
        };
        match option {
            Some(b"--blur") => pectin_window_blur_bench(conn),
            Some(b"--coverage") => pectin_window_coverage_test(conn, 1),
            Some(b"--short") => pectin_window_short_draws(conn, 1),
            Some(b"--gradient") => pectin_window_gradient_program(conn, 1),
            Some(b"--hdr") => hdr(conn, 1).into(),
            _ => pectin_window_draws(true, conn, ptr::null_mut(), &mut false),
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
        if pectin_window_coverage_test(0, 0) != 0
            || pectin_window_gradient_program(0, 0) != 0
            || hdr(0, 0)
        {
            return 1;
        }
        let alone = v3d::window::submissions(backend);
        let mut complete = false;
        let status = pectin_window_draws(false, 0, backend, &mut complete);
        if !complete {
            // Includes the successful MFWS_PROBE early exit.
            return status;
        }
        let total = v3d::window::submissions(backend);
        let batched = total.wrapping_sub(alone);
        println!("offline: {total} CL submit(s) encoded, {batched} of them batched draws");
        let mut failed = !(6..=26).contains(&batched);
        if failed {
            println!("FAIL expected batched jobs across Wave 1-6 targets");
        }
        pectin_window_test_clearfold_synctrack(0, backend);
        pectin_window_test_mip_levels(0, backend);
        pectin_window_test_scanout_copy(0, backend);
        if pectin_window_test_scanout_conversion(0, backend) != 0 {
            return 1;
        }
        failed |= replay.is_some_and(|mode| !mode.passed());
        if pectin_window_short_draws(0, 0) != 0 || pectin_window_large_uploads(0, backend) != 0 {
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
