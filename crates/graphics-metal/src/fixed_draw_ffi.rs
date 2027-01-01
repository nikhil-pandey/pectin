//! Fixed program table reads and indirect stream writes for native/fixed_draw.h.
#![allow(
    unsafe_code,
    reason = "native/fixed_draw.h exports and borrowed shader memory"
)]

use crate::fixed_compute::{Compute, Dispatch};
use crate::fixed_draw::{Allocation, Draw, Layout, Packets, State, Stream, Uniform};
use core::{mem::offset_of, slice};

#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    first: u16,
    count: u16,
}

#[repr(C)]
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
    assert!(size_of::<Dispatch>() == 16 && align_of::<Dispatch>() == 4);
    assert!(offset_of!(Dispatch, base) == 0 && offset_of!(Dispatch, groups) == 4);
    assert!(offset_of!(Dispatch, offset) == 8 && offset_of!(Dispatch, threads) == 10);
    assert!(offset_of!(Dispatch, single_segment) == 11 && offset_of!(Dispatch, saxpy) == 12);
    assert!(size_of::<Compute>() == 36 && align_of::<Compute>() == 4);
    assert!(offset_of!(Compute, cfg) == 0 && offset_of!(Compute, inputs) == 32);
    assert!(size_of::<Layout>() == 10 && align_of::<Layout>() == 1);
    assert!(offset_of!(Layout, stride) == 0 && offset_of!(Layout, count) == 1);
    assert!(offset_of!(Layout, offsets) == 2 && offset_of!(Layout, components) == 6);
    assert!(size_of::<Allocation>() == 12 && align_of::<Allocation>() == 4);
    assert!(offset_of!(Allocation, start) == 0 && offset_of!(Allocation, address) == 4);
    assert!(offset_of!(Allocation, valid) == 8);
    assert!(size_of::<Stream>() == 16 && align_of::<Stream>() == 8);
    assert!(offset_of!(Stream, size) == 0 && offset_of!(Stream, base) == 8);
    assert!(offset_of!(Stream, used) == 12);
    assert!(size_of::<State>() == 44 && align_of::<State>() == 4);
    assert!(offset_of!(State, record) == 0 && offset_of!(State, uniforms) == 12);
    assert!(offset_of!(State, attributes) == 24 && offset_of!(State, vectors) == 40);
    assert!(size_of::<Uniform>() == 8 && align_of::<Uniform>() == 4);
    assert!(offset_of!(Uniform, kind) == 0 && offset_of!(Uniform, value) == 4);
    assert!(size_of::<Range>() == 4 && align_of::<Range>() == 2);
    assert!(offset_of!(Range, first) == 0 && offset_of!(Range, count) == 2);
    assert!(size_of::<Bindings>() == 64 && align_of::<Bindings>() == 8);
    assert!(offset_of!(Bindings, table) == 0 && offset_of!(Bindings, entries) == 8);
    assert!(offset_of!(Bindings, width) == 16 && offset_of!(Bindings, height) == 24);
    assert!(offset_of!(Bindings, cpu) == 32 && offset_of!(Bindings, constants) == 40);
    assert!(offset_of!(Bindings, storage) == 48);
    assert!(size_of::<Draw>() == 40 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, used) == 0 && offset_of!(Draw, capacity) == 8);
    assert!(offset_of!(Draw, pipeline) == 12 && offset_of!(Draw, pipelines) == 16);
    assert!(offset_of!(Draw, count) == 20 && offset_of!(Draw, index) == 24);
    assert!(offset_of!(Draw, index_width) == 28 && offset_of!(Draw, blend) == 32);
    assert!(offset_of!(Draw, cull) == 36 && offset_of!(Draw, depth) == 37);
    assert!(offset_of!(Draw, write_depth) == 38);
    assert!(size_of::<Packets>() == 7 && align_of::<Packets>() == 1);
    assert!(offset_of!(Packets, valid) == 0 && offset_of!(Packets, reverse) == 1);
    assert!(offset_of!(Packets, write_depth) == 2 && offset_of!(Packets, compare) == 3);
    assert!(offset_of!(Packets, blend) == 4 && offset_of!(Packets, source_factor) == 5);
    assert!(offset_of!(Packets, index_type) == 6);
};

// SAFETY: Sole immutable definitions of the two fixed layouts in renderer/draw.h.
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

/// # Safety
/// Supply the generated uniform table, readable selected constants when present
/// and writable indirect storage as specified in native/fixed_draw.h.
// SAFETY: Unique fixed compute entry. The renderer owns all mappings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_compute(
    stream: Stream,
    bindings: Bindings,
    range: Range,
    dispatch: Dispatch,
) -> Compute {
    dispatch.plan(stream, |cursor| {
        // SAFETY: The caller lends the stream for this synchronous dispatch.
        unsafe { bindings.write(cursor, range) }
    })
}

/// # Safety
/// Supply a writable cursor and the same uniform storage as for a dispatch.
// SAFETY: Only the comparison fixture inspects a single uniform allocation.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_uniforms(
    stream: &mut Stream,
    bindings: Bindings,
    range: Range,
) -> u32 {
    // SAFETY: The caller retains the program and lends the output for this call.
    unsafe { bindings.write(stream, range) }
}

/// # Safety
/// Lend three initialized program ranges and one layout. Supply the same
/// storage as pectin_metal_fixed_compute for all three programs.
// SAFETY: Unique native/fixed_draw.h record entry. No storage is retained.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_state(
    stream: &mut Stream,
    bindings: Bindings,
    ranges: &[Range; 3],
    layout: &Layout,
    vertex: u32,
) -> State {
    // SAFETY: Each stage uses its own range and a new reservation in the
    // same exclusive mapping. A failed allocation does not skip later stages.
    let uniforms = ranges.map(|range| unsafe { bindings.write(stream, range) });
    stream.state(vertex, layout, uniforms)
}

// SAFETY: Unique native/fixed_draw.h packet selection entry with copied fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_packets(draw: Draw) -> Packets {
    draw.packets()
}
