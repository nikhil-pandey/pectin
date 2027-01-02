//! Pi 5 instruction checks from tests/pi/instructions.c at f90425c6.
#![cfg_attr(all(target_os = "macos", target_arch = "aarch64", not(test)), no_main)]
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[cfg(all(target_os = "macos", target_arch = "aarch64", not(test)))]
#[path = "instructions/atomics.rs"]
mod atomics;
#[cfg(all(target_os = "macos", target_arch = "aarch64", not(test)))]
#[path = "instructions/blas.rs"]
mod blas;
#[cfg(all(target_os = "macos", target_arch = "aarch64", not(test)))]
#[path = "instructions/process.rs"]
mod process;

#[cfg(all(target_os = "macos", target_arch = "aarch64", not(test)))]
fn run() -> bool {
    use process::{SIGBUS, check};

    let Some(mut shared) = atomics::Page::new() else {
        return false;
    };
    shared.prepare_shared();
    let mut passed = check(c"every unaligned atomic instruction", atomics::each, 0);
    passed &= check(c"additions from four threads", atomics::threads, 0);
    passed &= check(c"copy-on-write memory", || shared.copy_on_write(), 0);
    passed &= shared.parent_unchanged();
    passed &= check(
        c"across 16 bytes, must crash",
        atomics::across_16_bytes,
        SIGBUS,
    );
    passed &= check(c"read-only memory, must crash", atomics::read_only, SIGBUS);
    passed &= check(c"cblas_zscal", blas::scale, 0);
    passed &= check(c"cblas_zgeru and cblas_cgeru", blas::products, 0);
    passed &= check(c"time of atomics", atomics::time, 0);
    passed &= check(c"time of BLAS", blas::time, 0);
    passed
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn main() -> std::process::ExitCode {
    eprintln!("instructions requires ARM64 macOS and Accelerate");
    std::process::ExitCode::from(2)
}
