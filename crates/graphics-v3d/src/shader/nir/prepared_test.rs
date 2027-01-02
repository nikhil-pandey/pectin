//! Prepared shader disk-cache workload from test_prepared.c at f399247a.
#![allow(
    unsafe_code,
    reason = "Mesa inline builders and the two offline device lifetimes"
)]

use super::Nir;
use crate::abi::Device;
use crate::shader::{cache, ffi, mesa::Compiler, sys::Bytes};
use crate::{device_ffi, offline_ffi};
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use std::boxed::Box;
use std::fs::{OpenOptions, read_dir};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;

const DIRECTORY: &CStr = c"prepared-cache";
type Raw = *mut c_void;
type Builder = [MaybeUninit<u64>; 5];
type Immediate = unsafe extern "C" fn(&mut Builder, Raw, f64) -> Raw;

// SAFETY: device_mesa.c checks the pinned builder size and binds the actual
// inline helpers. All definitions and variables belong to one live NIR root.
unsafe extern "C" {
    fn pectin_prepared_builder(b: &mut Builder, device: *mut Device, kernel: bool) -> Raw;
    fn pectin_prepared_variable(shader: Raw, input: bool) -> Raw;
    fn pectin_prepared_validate(shader: Raw);
    safe static pectin_prepared_load_var: unsafe extern "C" fn(&mut Builder, Raw) -> Raw;
    safe static pectin_prepared_store_var: unsafe extern "C" fn(&mut Builder, Raw, Raw, u32);
    safe static pectin_prepared_fmul_imm: Immediate;
    safe static pectin_prepared_fadd_imm: Immediate;
    safe static pectin_prepared_fadd: unsafe extern "C" fn(&mut Builder, Raw, Raw) -> Raw;
}

fn fragment(compiler: &Compiler<'_>, scale: f32, prepared: &mut usize) -> Bytes {
    let b = &mut [MaybeUninit::uninit(); 5];
    // SAFETY: The compiler keeps Mesa types and options alive. Transfer the
    // unique fragment root to Nir before appending the two vec4 variables.
    let mut shader = unsafe {
        let raw = pectin_prepared_builder(b, compiler.device(), false);
        let owner = Nir::take(raw).unwrap();
        let uv = pectin_prepared_variable(raw, true);
        let color = pectin_prepared_variable(raw, false);
        let input = pectin_prepared_load_var(b, uv);
        let scaled = pectin_prepared_fmul_imm(b, input, scale.into());
        let identity = pectin_prepared_fmul_imm(b, input, 1.0);
        let sum = pectin_prepared_fadd(b, scaled, identity);
        let result = pectin_prepared_fadd_imm(b, sum, 0.0);
        pectin_prepared_store_var(b, color, result, 0xf);
        owner
    };
    shader.stored(compiler, |shader| {
        *prepared += 1;
        shader.render();
    });
    // SAFETY: The validated shader stays live until serialization finishes.
    unsafe { pectin_prepared_validate(shader.raw()) };
    shader.serialize().unwrap()
}

fn damage_entries() {
    // The on-disk header is magic, key, four u32 fields and checksum.
    const HEADER_BYTES: u64 = 8 + 32 + 4 * 4 + 32;
    for entry in read_dir(DIRECTORY.to_str().unwrap()).unwrap() {
        let entry = entry.unwrap();
        if cache::is_entry(entry.file_name().as_bytes()) {
            let file = OpenOptions::new().write(true).open(entry.path()).unwrap();
            assert_eq!(file.write_at(b"damaged", HEADER_BYTES + 8).unwrap(), 7);
        }
    }
}

fn enable(compiler: &Compiler<'_>) {
    // SAFETY: The compiler lends its live device and the directory is static.
    assert!(unsafe { ffi::set_cache_directory(compiler.device(), DIRECTORY.as_ptr()) });
}

/// # Safety
/// Keep the compiler's initialized offline backend alive and idle between calls.
unsafe fn check(compiler: &Compiler<'_>, backend: *mut offline_ffi::Offline) {
    let mut prepared = 0;
    let direct = fragment(compiler, 2.0, &mut prepared);
    let twice = fragment(compiler, 2.0, &mut prepared);
    assert!(prepared == 2 && *direct == *twice);

    enable(compiler);
    let first = fragment(compiler, 2.0, &mut prepared);
    assert_eq!(prepared, 3);
    let second = fragment(compiler, 2.0, &mut prepared);
    assert!(prepared == 3 && *first == *second);
    let other = fragment(compiler, 3.0, &mut prepared);
    assert!(prepared == 4 && *first != *other);

    // A second device has an empty in-memory cache and the same disk store.
    let mut again = MaybeUninit::<Device>::uninit();
    let dev = again.as_mut_ptr();
    // SAFETY: The original backend outlives both stationary device records.
    // They are used serially, with all shaders released before teardown.
    unsafe {
        assert!(device_ffi::initialize(
            dev,
            offline_ffi::OFFLINE.table,
            backend.cast()
        ));
        let next = Compiler::new(dev, null_mut());
        enable(&next);
        let later = fragment(&next, 2.0, &mut prepared);
        assert!(prepared == 4 && *first == *later);
    }

    damage_entries();
    let repaired = fragment(compiler, 2.0, &mut prepared);
    assert!(prepared == 5 && *first == *repaired);

    let b = &mut [MaybeUninit::uninit(); 5];
    // SAFETY: This fresh compute root transfers directly to its sole owner.
    let kernel = unsafe { Nir::take(pectin_prepared_builder(b, compiler.device(), true)).unwrap() };
    let copy = kernel.duplicate().unwrap();
    for mut shader in [kernel, copy] {
        shader.stored(compiler, |shader| {
            prepared += 1;
            shader.optimize();
        });
    }
    assert_eq!(prepared, 6);
    // SAFETY: The second compiler and all its NIR roots are gone.
    unsafe { device_ffi::finish(dev) };
}

// SAFETY: This archive supplies the only entry point of the prepared shader workload.
#[unsafe(export_name = "main")]
extern "C" fn prepared() -> i32 {
    let mut gpu = Box::<offline_ffi::Offline>::new_uninit();
    let mut device = MaybeUninit::<Device>::uninit();
    let dev = device.as_mut_ptr();
    // SAFETY: The initialized backend stays at a stable address until both
    // devices and all compiler borrows have been released.
    unsafe {
        offline_ffi::initialize(gpu.as_mut_ptr());
        assert!(device_ffi::initialize(
            dev,
            offline_ffi::OFFLINE.table,
            gpu.as_mut_ptr().cast()
        ));
        check(&Compiler::new(dev, null_mut()), gpu.as_mut_ptr());
        device_ffi::finish(dev);
    }
    std::println!(
        "PASS a shader is prepared once, also for the next process, and again if its file is damaged"
    );
    0
}
