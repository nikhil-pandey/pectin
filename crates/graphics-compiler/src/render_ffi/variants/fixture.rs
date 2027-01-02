//! Offline variant requests share the native ops and keep each Mesa job
//! on the calling thread's stack through worker joins. compiler_abi.c
//! verifies the size and alignment of each opaque frame.

use super::{Context, Entry, Ops, Pipeline, Request, VariantKey};
use core::mem::MaybeUninit;
use core::ptr;

#[cfg(native_config_test)]
mod config;
#[cfg(native_config_test)]
pub(crate) use config::*;

#[repr(C, align(8))]
struct Frame<const N: usize>([MaybeUninit<u8>; N]);

const _: () = {
    assert!(size_of::<Frame<1808>>() == 1808 && align_of::<Frame<1808>>() == 8);
};

// SAFETY: The compiler publishes its actual immutable static operation
// table with the layout from graphics/compiler/mfcs_render.h.
unsafe extern "C" {
    fn pectin_fixture_variants() -> *const Ops;
}

fn ops() -> &'static Ops {
    // SAFETY: Neither the table nor its native lenders can be replaced.
    unsafe { &*pectin_fixture_variants() }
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
    let mut job = MaybeUninit::<Frame<1808>>::uninit();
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
