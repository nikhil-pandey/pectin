//! Standalone compiler fixtures from tests/graphics/test_{grid,address_space,targets}.c
//! at 56068412. Each invocation owns a fresh compiler and one assembled AIR module.
#![allow(
    unsafe_code,
    reason = "Offline compiler storage, borrowed Metal descriptors and Mesa shader lifetimes"
)]

mod address_space;
#[cfg(feature = "comparison")]
mod argument_buffer;
#[cfg(feature = "comparison")]
mod clip;
#[cfg(native_config_test)]
mod config;
mod grid;
mod nir;
#[cfg(feature = "comparison")]
pub(crate) mod partial_groups;
#[cfg(native_shared_jobs)]
mod shared;
#[cfg(native_split_pass)]
mod split;
mod targets;

use crate::compiler_ffi::{
    KernelOptions, create_pipeline, destroy_pipeline, dispatch_compute, startup::initialize_backend,
};
#[cfg(feature = "comparison")]
use crate::pass::creation::Descriptor as Pass;
use crate::pass_ffi::{begin_pass, end_pass};
#[cfg(feature = "comparison")]
use crate::render_ffi::Descriptor;
#[cfg(feature = "comparison")]
use crate::render_ffi::variants::fixture::variant;
use crate::render_ffi::{
    create_render_pipeline as mfrp_pipeline_create,
    destroy_render_pipeline as mfrp_pipeline_destroy,
};
use core::ffi::{CStr, c_int, c_void};
use core::ptr::NonNull;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler::{create_buffer, offline_backend};
use std::fs::File;
use std::io::Read;

#[cfg(feature = "comparison")]
struct TranslationSlots {
    lock: *mut c_void,
    condition: *mut c_void,
    state: *const c_int,
    error: *const core::ffi::c_char,
}

#[cfg(feature = "comparison")]
/// # Safety
/// Keep the pipeline live until the last unlock. Only read state and
/// diagnostics with its mutex held.
unsafe fn translation_slots(pipeline: *mut c_void) -> TranslationSlots {
    // SAFETY: The SDK supplied the offsets for this pipeline's pthread
    // storage, translation state and diagnostic buffer.
    unsafe {
        let [lock, condition, state, error] = pectin_translation_layout;
        TranslationSlots {
            lock: pipeline.byte_add(lock),
            condition: pipeline.byte_add(condition),
            state: pipeline.byte_add(state).cast(),
            error: pipeline.byte_add(error).cast(),
        }
    }
}

// SAFETY: compiler_abi.c provides offsetof for the live native pipeline.
// pthread.h declares the condition wait and mutex operations.
#[cfg(feature = "comparison")]
unsafe extern "C" {
    static pectin_translation_layout: [usize; 4];
    fn pthread_cond_wait(cond: *mut c_void, lock: *mut c_void) -> c_int;
    fn pthread_mutex_lock(lock: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(lock: *mut c_void) -> c_int;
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
    fn initialize((ops, backend): (*const c_void, *mut c_void)) -> Option<Self> {
        // SAFETY: Each binary initializes the native globals once. The
        // supplied backend and matching table have process lifetime.
        let device = unsafe { initialize_backend(ops, backend) }?;
        Some(Self {
            #[cfg(feature = "comparison")]
            backend,
            device,
            bitcode: Vec::new(),
        })
    }

    fn open(name: &str) -> Option<Self> {
        #[cfg(feature = "comparison")]
        if name == "partial_groups" {
            // This fixture opens the module again for each dispatch case.
            return Self::initialize(offline_backend());
        }
        #[cfg(native_shared_jobs)]
        if name == "shared_jobs" {
            return shared::open();
        }
        let path = format!("{name}.bc");
        #[cfg(feature = "comparison")]
        if matches!(name, "clip" | "config") {
            let mut bytes = Vec::new();
            File::open(path)
                .ok()?
                .take(16384)
                .read_to_end(&mut bytes)
                .ok()?;
            let backend = offline_backend();
            if bytes.is_empty() || bytes.len() == 16384 {
                return None;
            }
            let mut fixture = Self::initialize(backend)?;
            fixture.bitcode = bytes;
            return Some(fixture);
        }
        let backend = offline_backend();
        let file = File::open(path).ok()?;
        let mut fixture = Self::initialize(backend)?;
        file.take(1 << 16).read_to_end(&mut fixture.bitcode).ok()?;
        Some(fixture)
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
    #[cfg(native_shared_jobs)]
    let name = String::from("shared_jobs");
    #[cfg(native_split_pass)]
    let name = String::from("split_pass");
    #[cfg(not(any(native_shared_jobs, native_split_pass)))]
    let Some(name) = std::env::args().nth(1) else {
        return 1;
    };
    #[cfg(native_split_pass)]
    if name == "split_pass" {
        return split::main();
    }
    let workload = match name.as_str() {
        "address_space" => address_space::run,
        #[cfg(feature = "comparison")]
        "argument_buffer" => argument_buffer::run,
        #[cfg(feature = "comparison")]
        "clip" => clip::run,
        #[cfg(native_config_test)]
        "config" => config::run,
        "grid" => grid::run,
        #[cfg(feature = "comparison")]
        "partial_groups" => partial_groups::run,
        #[cfg(native_shared_jobs)]
        "shared_jobs" => shared::run,
        "targets" => targets::run,
        _ => return 1,
    };
    let Some(fixture) = Fixture::open(&name) else {
        return 1;
    };
    c_int::from(!workload(&fixture))
}
