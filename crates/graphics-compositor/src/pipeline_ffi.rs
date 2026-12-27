//! Private pipeline.h exports for the compositor.
#![allow(
    unsafe_code,
    reason = "C entry points, locked cache tables and native shader compilation"
)]

use crate::pipeline::{self, CACHE_SIZE, CacheSlot, CompilePlan, Pipeline};

// SAFETY: Unique by-value entry point matching pipeline.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pipeline_key(settings: Pipeline) -> u64 {
    settings.key()
}

/// # Safety
/// The caller holds g_lock and lends exclusive access to the 31 initialized
/// entries of g_cprogs until return. It validates opcodes with mfws_cprog_ok.
// SAFETY: Unique export matching pipeline.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_key(
    programs: *mut [u32; 31],
    second: bool,
    program: u32,
    clamp: bool,
    texels: bool,
    mip: bool,
) -> u64 {
    // SAFETY: The table is static, aligned and exclusively lent under g_lock.
    let table = unsafe { &mut *programs };
    pipeline::texture_key(table, second, program, clamp, texels, mip)
}

type Compile = unsafe extern "C" fn(u32, u64, CompilePlan) -> bool;

/// # Safety
/// Under g_lock, lend an aligned, initialized, exclusive table of CACHE_SIZE
/// entries through the call. The synchronous compiler must accept the given
/// slot, key and plan without accessing the table or reentering this lookup.
// SAFETY: Unique definition of the pipeline.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cached_pipeline(
    slots: *mut [CacheSlot; CACHE_SIZE],
    key: u64,
    compile: Compile,
) -> u32 {
    // SAFETY: The caller exclusively lends all initialized slots under g_lock.
    let slots = unsafe { &mut *slots };
    pipeline::cached_pipeline(slots, key, |index, plan| {
        // SAFETY: The live callback receives a bounded index and a by-value
        // plan. Its compiled pipeline storage is disjoint from the metadata.
        unsafe { compile(index, key, plan) }
    })
    .unwrap_or(CACHE_SIZE as u32)
}
