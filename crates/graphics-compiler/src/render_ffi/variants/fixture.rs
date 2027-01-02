//! Offline variant requests share the native ops and keep each Mesa job
//! on the calling thread's stack through worker joins. compiler_abi.c
//! verifies the size and alignment of each opaque frame.

use super::{Context, Entry, Frame, Ops, Pipeline, Request, VariantKey, lifetime};
use core::mem::MaybeUninit;
use core::ptr;

#[cfg(native_config_test)]
mod config;
#[cfg(native_config_test)]
pub(crate) use config::*;

fn ops() -> &'static Ops {
    lifetime::creation().variants
}

/// # Safety
/// Supply a completed variant retained by its pipeline through all input checks.
pub(crate) unsafe fn program(entry: Entry) -> pectin_graphics_v3d::compiler::FragmentProgram {
    // SAFETY: The canonical lender accessor returns the variant's live pipeline.
    unsafe {
        pectin_graphics_v3d::compiler::FragmentProgram::inspect((ops().lenders.pipeline)(entry))
    }
}

/// # Safety
/// Supply a retained, translated pipeline. Keep it alive for any subsequent
/// observations of the returned variant.
pub(crate) unsafe fn variant(pipeline: Pipeline, key: &VariantKey, error: &mut [u8]) -> Entry {
    let mut job = MaybeUninit::<Frame<1776>>::uninit();
    Context {
        lookup: ops().lenders.lookup,
        pipeline,
        error: error.as_mut_ptr().cast(),
        size: error.len(),
    }
    .request(
        ops(),
        Request::Draw,
        key,
        ptr::null_mut(),
        job.as_mut_ptr().cast(),
    )
}
