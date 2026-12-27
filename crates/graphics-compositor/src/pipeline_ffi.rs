//! Private pipeline.h exports for the compositor.
#![allow(
    unsafe_code,
    reason = "C entry points and the locked color program table"
)]

use crate::pipeline::{self, Pipeline};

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
