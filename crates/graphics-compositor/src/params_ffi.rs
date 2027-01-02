//! Fill the parameter ring from borrowed client arrays.
#![allow(unsafe_code, reason = "C supplies uninitialized mapped UBO storage")]

use crate::params::{Input, Params, STRIDE};
use core::mem::MaybeUninit;

/// # Safety
/// The caller holds the compositor lock and lends aligned, exclusive output
/// storage of the declared byte length. It reserves one stride per selected program after
/// the base block. The draw projection supplies a stable input whose array
/// pointers refer to the indicated lengths, disjoint from the output. Opaque
/// arrays may be partly initialized. No pointer is retained.
pub(crate) unsafe fn write(out: *mut Params, bytes: u32, input: &Input<'_>) {
    let bytes = bytes as usize;
    assert!((STRIDE..=3 * STRIDE).contains(&bytes) && bytes.is_multiple_of(STRIDE));
    // SAFETY: The first stride is exactly one Params and every field admits
    // zero bits. The remaining reserved blocks are disjoint and may contain
    // old or unwritten bytes. Only the program payloads will be overwritten.
    let (block, programs) = unsafe {
        out.write_bytes(0, 1);
        let tail = out.add(1).cast::<MaybeUninit<u8>>();
        (
            &mut *out,
            core::slice::from_raw_parts_mut(tail, bytes - STRIDE),
        )
    };
    block.write(input, programs);
}
