//! Standalone compiler fixtures from tests/graphics/test_{grid,address_space,targets}.c
//! at 56068412. Each invocation owns a fresh compiler and one assembled AIR module.
#![allow(
    unsafe_code,
    reason = "Offline compiler storage, borrowed Metal descriptors and Mesa shader lifetimes"
)]

mod address_space;
#[cfg(feature = "comparison")]
mod argument_buffer;
mod grid;
mod nir;
mod targets;

use crate::compiler_ffi::Bindings;
use crate::pass::creation::Descriptor as Pass;
use crate::render_ffi::Descriptor;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler::{create_buffer, offline_backend};
use std::fs::File;
use std::io::Read;

type Dimensions = [u32; 3];

// SAFETY: mfcs.h supplies the synchronous backend entry. The private device
// has static storage in compiler_abi.c and only this process uses it.
unsafe extern "C" {
    fn mfcs_init_backend(ops: *const c_void, backend: *mut c_void) -> c_int;
    fn pectin_fixture_device() -> *mut c_void;
}

// SAFETY: mfcs.h borrows the supplied descriptors and arrays through each
// synchronous call. Every successful create or begin returns one handle.
// compiler_abi.c lends the mapped grid following a dispatch.
unsafe extern "C" {
    fn mfcs_pipeline_create(
        bitcode: *const u8,
        size: usize,
        name: *const c_char,
        constants: *const c_void,
        error: *mut u8,
        capacity: usize,
    ) -> *mut c_void;
    fn mfcs_dispatch(
        pipeline: *mut c_void,
        bindings: &Bindings,
        groups: &Dimensions,
        local: &Dimensions,
        grid: *const Dimensions,
        error: *mut u8,
        capacity: usize,
    ) -> c_int;
    fn pectin_fixture_grid() -> *const Dimensions;
    fn mfcs_pipeline_destroy(pipeline: *mut c_void);
    fn mfrp_pipeline_create(desc: &Descriptor, error: *mut u8, capacity: usize) -> *mut c_void;
    fn mfrp_pipeline_destroy(pipeline: *mut c_void);
    fn mfrp_pass_begin(desc: &Pass, error: *mut u8, capacity: usize) -> *mut c_void;
    fn mfrp_pass_end(pass: *mut c_void, gpu_us: *mut u64, error: *mut u8, capacity: usize)
    -> c_int;
}

fn diagnostic(error: &[u8]) -> std::borrow::Cow<'_, str> {
    CStr::from_bytes_until_nul(error)
        .expect("unterminated compiler diagnostic")
        .to_string_lossy()
}

struct Fixture {
    #[cfg(feature = "comparison")]
    backend: *mut c_void,
    device: NonNull<c_void>,
    bitcode: Vec<u8>,
}

impl Fixture {
    fn open(name: &str) -> Option<Self> {
        let (ops, backend) = offline_backend();
        let file = File::open(format!("{name}.bc")).ok()?;
        // SAFETY: Each binary initializes the native globals once. The
        // supplied offline log and matching table have process lifetime.
        if unsafe { mfcs_init_backend(ops, backend) } == 0 {
            return None;
        }
        let mut bitcode = Vec::new();
        file.take(1 << 16).read_to_end(&mut bitcode).ok()?;
        // SAFETY: Only the initialized device is used below.
        let device = NonNull::new(unsafe { pectin_fixture_device() })?;
        Some(Self {
            #[cfg(feature = "comparison")]
            backend,
            device,
            bitcode,
        })
    }

    fn buffer(&self, bytes: u32, name: &CStr) -> (u32, u32, u32) {
        // SAFETY: The offline device retains these mapped buffers to process
        // exit. Read their initialized binding fields before any submissions.
        unsafe {
            let buffer = create_buffer(self.device.as_ptr(), bytes, name, true).cast::<Buffer>();
            let buffer = buffer.as_ref().expect("offline buffer");
            (buffer.handle, buffer.offset, buffer.size)
        }
    }
}

// SAFETY: The standalone archive supplies the sole native main.
#[unsafe(export_name = "main")]
extern "C" fn run() -> c_int {
    let Some(name) = std::env::args().nth(1) else {
        return 1;
    };
    let workload = match name.as_str() {
        "address_space" => address_space::run,
        #[cfg(feature = "comparison")]
        "argument_buffer" => argument_buffer::run,
        "grid" => grid::run,
        "targets" => targets::run,
        _ => return 1,
    };
    let Some(fixture) = Fixture::open(&name) else {
        return 1;
    };
    c_int::from(!workload(&fixture))
}
