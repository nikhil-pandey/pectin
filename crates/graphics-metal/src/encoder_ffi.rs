//! The native encoder owns all object references, byte storage and synchronization.
#![allow(
    unsafe_code,
    reason = "native/encoder.h and native/sampler.h declare the plug-in exports"
)]

use crate::encoder::{self, ArrayElement, DecodedSampler, Geometry, InlineCopy, Record, Sampler};
use crate::recording::{self, Pointer};
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<ArrayElement>() == 16 && align_of::<ArrayElement>() == 8);
    assert!(offset_of!(ArrayElement, element) == 0 && offset_of!(ArrayElement, index) == 8);
    assert!(size_of::<Record>() == 16 && align_of::<Record>() == 8);
    assert!(offset_of!(Record, offset) == 0 && offset_of!(Record, valid) == 8);
    assert!(size_of::<Sampler>() == 20 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, normalized) == 0 && offset_of!(Sampler, min_linear) == 1);
    assert!(offset_of!(Sampler, mag_linear) == 2 && offset_of!(Sampler, mip) == 3);
    assert!(offset_of!(Sampler, addr_s) == 4 && offset_of!(Sampler, addr_t) == 5);
    assert!(offset_of!(Sampler, addr_r) == 6 && offset_of!(Sampler, border) == 7);
    assert!(offset_of!(Sampler, compare) == 8 && offset_of!(Sampler, aniso) == 9);
    assert!(offset_of!(Sampler, lod_min) == 12 && offset_of!(Sampler, lod_max) == 16);
    assert!(size_of::<DecodedSampler>() == 24 && align_of::<DecodedSampler>() == 4);
    assert!(offset_of!(DecodedSampler, sampler) == 0 && offset_of!(DecodedSampler, valid) == 20);
    assert!(size_of::<Geometry>() == 16 && align_of::<Geometry>() == 4);
    assert!(offset_of!(Geometry, kind) == 0 && offset_of!(Geometry, stride) == 4);
    assert!(offset_of!(Geometry, color_offset) == 8 && offset_of!(Geometry, packed) == 12);
    assert!(size_of::<InlineCopy>() == 1);
    assert!(size_of::<Pointer>() == 16 && align_of::<Pointer>() == 8);
    assert!(offset_of!(Pointer, max_count) == 0 && offset_of!(Pointer, width) == 8);
    assert!(offset_of!(Pointer, count_index) == 9 && offset_of!(Pointer, range) == 10);
    assert!(offset_of!(Pointer, objects) == 11);
};

/// # Safety
/// The selector name must be a readable, immutable C string for this call.
// SAFETY: Unique native/encoder.h symbol. The invocation remains in Objective-C.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_recorded_pointer(
    name: *const c_char,
    index: usize,
    arguments: usize,
) -> Pointer {
    // SAFETY: sel_getName supplies a NUL-terminated name or the caller uses "".
    let name = unsafe { CStr::from_ptr(name) }.to_bytes();
    recording::pointer(name, index, arguments).unwrap_or_default()
}

// SAFETY: Unique native/encoder.h symbol. All inputs and results are copied values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_argument_offset(
    base: usize,
    element: usize,
    stride: usize,
    reflected: bool,
) -> usize {
    encoder::argument_offset(base, element, stride, reflected)
}

// SAFETY: Unique native/encoder.h symbol. The reflected array remains in Objective-C.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_array_element(index: usize, ids: usize, length: usize) -> ArrayElement {
    encoder::array_element(index, ids, length)
}

// SAFETY: Unique native/encoder.h symbol. Rust sees only byte counts and indices.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_record(
    length: usize,
    base: usize,
    index: usize,
    stride: usize,
    bytes: usize,
) -> Record {
    encoder::record(length, base, index, stride, bytes)
}

// SAFETY: Unique native/sampler.h symbol. The native sampler is passed by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_sampler_id(sampler: Sampler) -> u64 {
    sampler.id()
}

// SAFETY: Unique native/sampler.h symbol. The validity flag and sampler are output values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_decode_sampler(id: u64) -> DecodedSampler {
    Sampler::decode(id)
}

// SAFETY: Unique native/encoder.h symbol. The locked table stays with the caller.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_texture_id(issued: u32) -> u64 {
    encoder::texture_id(issued)
}

// SAFETY: Unique native/encoder.h symbol. The texture array stays with the caller.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_texture_count(first: usize, count: usize, limit: usize) -> usize {
    encoder::texture_count(first, count, limit)
}

// SAFETY: Unique native/encoder.h symbol. Only a configuration byte and flag are read.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_geometry(kind: u8, packed: bool) -> Geometry {
    encoder::geometry(kind, packed)
}

// SAFETY: Unique native/encoder.h symbol. The storage choice enum is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_inline_copy(length: usize, capacity: usize, local: usize) -> InlineCopy {
    encoder::inline_copy(length, capacity, local)
}
