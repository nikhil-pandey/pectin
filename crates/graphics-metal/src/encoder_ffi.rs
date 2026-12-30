//! The native encoder owns all object references, byte storage and synchronization.
#![allow(
    unsafe_code,
    reason = "native/encoder.h and native/sampler.h declare the plug-in exports"
)]

pub(crate) mod reflection;

use crate::encoder::{self, Geometry, InlineCopy, Record, Sampler, SamplerBinding};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Record>() == 16 && align_of::<Record>() == 8);
    assert!(offset_of!(Record, offset) == 0 && offset_of!(Record, valid) == 8);
    assert!(size_of::<Sampler>() == 20 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, normalized) == 0 && offset_of!(Sampler, min_linear) == 1);
    assert!(offset_of!(Sampler, mag_linear) == 2 && offset_of!(Sampler, mip) == 3);
    assert!(offset_of!(Sampler, addr_s) == 4 && offset_of!(Sampler, addr_t) == 5);
    assert!(offset_of!(Sampler, addr_r) == 6 && offset_of!(Sampler, border) == 7);
    assert!(offset_of!(Sampler, compare) == 8 && offset_of!(Sampler, aniso) == 9);
    assert!(offset_of!(Sampler, lod_min) == 12 && offset_of!(Sampler, lod_max) == 16);
    assert!(size_of::<SamplerBinding>() == 20 && align_of::<SamplerBinding>() == 4);
    assert!(offset_of!(SamplerBinding, valid) == 0 && offset_of!(SamplerBinding, min_linear) == 1);
    assert!(offset_of!(SamplerBinding, mag_linear) == 2 && offset_of!(SamplerBinding, addr_s) == 3);
    assert!(offset_of!(SamplerBinding, addr_t) == 4 && offset_of!(SamplerBinding, normalized) == 5);
    assert!(offset_of!(SamplerBinding, border) == 6 && offset_of!(SamplerBinding, mip) == 7);
    assert!(offset_of!(SamplerBinding, addr_r) == 8 && offset_of!(SamplerBinding, compare) == 9);
    assert!(
        offset_of!(SamplerBinding, lod_clamp) == 10 && offset_of!(SamplerBinding, max_aniso) == 11
    );
    assert!(offset_of!(SamplerBinding, lod_min) == 12 && offset_of!(SamplerBinding, lod_max) == 16);
    assert!(size_of::<Geometry>() == 16 && align_of::<Geometry>() == 4);
    assert!(offset_of!(Geometry, kind) == 0 && offset_of!(Geometry, stride) == 4);
    assert!(offset_of!(Geometry, color_offset) == 8 && offset_of!(Geometry, packed) == 12);
    assert!(size_of::<InlineCopy>() == 1);
};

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

// SAFETY: Unique native/sampler.h definition. Only copied values cross this boundary.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_bind_sampler(
    sampler: Sampler,
    replace: bool,
    lo: f32,
    hi: f32,
) -> SamplerBinding {
    sampler.bind(replace.then_some((lo, hi)))
}

// SAFETY: Unique native/sampler.h definition. The resource ID and result are copied.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_arg_sampler(id: u64) -> SamplerBinding {
    Sampler::argument(id)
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

// SAFETY: Unique native/encoder.h symbol. The storage choice enum is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_inline_copy(length: usize, capacity: usize, local: usize) -> InlineCopy {
    encoder::inline_copy(length, capacity, local)
}
