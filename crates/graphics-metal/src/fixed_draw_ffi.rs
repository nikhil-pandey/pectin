//! Fixed program table reads and indirect stream writes for native/fixed_draw.h.
#![allow(
    unsafe_code,
    reason = "Metal renderer ABI, synchronous IOKit calls and borrowed shader memory"
)]

use crate::fixed_draw::{Allocation, Layout, Stream, Uniform};
use core::{mem::offset_of, slice};

#[path = "fixed_renderer.rs"]
mod renderer;

#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    first: u16,
    count: u16,
}

struct Bindings {
    table: *const Uniform,
    entries: usize,
    width: usize,
    height: usize,
    cpu: *mut u8,
    constants: *const u32,
    storage: [u32; 3],
}

const _: () = {
    assert!(size_of::<Layout>() == 10 && align_of::<Layout>() == 1);
    assert!(offset_of!(Layout, stride) == 0 && offset_of!(Layout, count) == 1);
    assert!(offset_of!(Layout, offsets) == 2 && offset_of!(Layout, components) == 6);
    assert!(size_of::<Allocation>() == 12 && align_of::<Allocation>() == 4);
    assert!(offset_of!(Allocation, start) == 0 && offset_of!(Allocation, address) == 4);
    assert!(offset_of!(Allocation, valid) == 8);
    assert!(size_of::<Stream>() == 16 && align_of::<Stream>() == 8);
    assert!(offset_of!(Stream, size) == 0 && offset_of!(Stream, base) == 8);
    assert!(offset_of!(Stream, used) == 12);
    assert!(size_of::<Uniform>() == 8 && align_of::<Uniform>() == 4);
    assert!(offset_of!(Uniform, kind) == 0 && offset_of!(Uniform, value) == 4);
    assert!(size_of::<Range>() == 4 && align_of::<Range>() == 2);
    assert!(offset_of!(Range, first) == 0 && offset_of!(Range, count) == 2);
};

// SAFETY: Sole immutable definitions of the two fixed layouts in native/fixed_draw.h.
#[unsafe(no_mangle)]
static pectin_quad: Layout = Layout::QUAD;
// SAFETY: Layout matches the vertex fields checked by native/fixed_draw.h.
#[unsafe(no_mangle)]
static pectin_mesh: Layout = Layout::MESH;

impl Bindings {
    /// # Safety
    /// The table and selected inline constants are readable for the call.
    /// The native renderer lends exclusive storage for each allocated block.
    unsafe fn write(&self, stream: &mut Stream, range: Range) -> u32 {
        let block = stream.uniforms(range.count);
        if !block.valid || self.cpu.is_null() {
            return 0;
        }
        let first = usize::from(range.first);
        let count = usize::from(range.count);
        if first + count > self.entries {
            return 0;
        }
        // SAFETY: The checked subrange belongs to the immutable generated table.
        let uniforms = unsafe { slice::from_raw_parts(self.table.add(first), count) };
        // SAFETY: The stream reserved count + 2 words at this byte offset.
        let words = unsafe { self.cpu.add(block.start as usize).cast::<u32>() };
        for (index, uniform) in uniforms.iter().enumerate() {
            let word = uniform.word(self.width, self.height, &self.storage, || {
                if self.constants.is_null() {
                    return 0;
                }
                // SAFETY: The selected generated program fixes the readable
                // inline words. Do not read unrelated or absent parameters.
                unsafe { self.constants.add(uniform.value as usize).read_unaligned() }
            });
            // SAFETY: Each word lies inside the fresh allocation.
            unsafe { words.add(index).write_unaligned(word) };
        }
        // SAFETY: Only the prefetch guard is written. The final word is padding.
        unsafe { words.add(count).write_unaligned(0) };
        block.address
    }
}
