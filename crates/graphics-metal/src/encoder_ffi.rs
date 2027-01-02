//! The native encoder owns all object references, byte storage and synchronization.
#![allow(
    unsafe_code,
    reason = "native/encoder.h and native/sampler.h declare the plug-in exports"
)]

pub(crate) mod reflection;
mod textures;

use crate::encoder::{self, Geometry, Record, Sampler, SamplerBinding};
use crate::encoder::{TextureEntry, TextureTable};
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

#[cfg(test)]
mod tests;

const _: () = {
    assert!(size_of::<TextureEntry>() == 16 && align_of::<TextureEntry>() == 8);
    assert!(offset_of!(TextureEntry, id) == 0 && offset_of!(TextureEntry, object) == 8);
    assert!(size_of::<TextureTable>() == 65544 && align_of::<TextureTable>() == 8);
    assert!(offset_of!(TextureTable, issued) == 0 && offset_of!(TextureTable, slots) == 8);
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

/// # Safety
/// Supply a null pointer or a stable buffer with an initialized resource ID
/// at the selected field if it fits. Finish any GPU wait before borrowing it.
/// Lend a disjoint output slot only for a sampler. Neither pointer escapes.
// SAFETY: Unique native/sampler.h entry for both render and compute arguments.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_argument_resource(
    bytes: *const u8,
    length: usize,
    binding: usize,
    field: u32,
    sampler: Option<&mut core::mem::MaybeUninit<SamplerBinding>>,
) -> u64 {
    let word = if !bytes.is_null()
        && let Some(offset) = encoder::resource_word(length, binding, field)
    {
        // SAFETY: Only the checked eight-byte field is borrowed. Client
        // offsets can be unaligned and adjacent bytes can be uninitialized.
        unsafe { bytes.add(offset).cast::<u64>().read_unaligned() }
    } else {
        0
    };
    if let Some(sampler) = sampler {
        sampler.write(Sampler::argument(word));
    }
    word
}

/// # Safety
/// Supply a field writable for eight bytes. Its offset may be unaligned.
// SAFETY: The native encoder validates the field in its retained buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_encode(field: *mut u8, value: u64) {
    // SAFETY: The native caller supplies one complete argument word.
    unsafe { write_word(field, value) }
}

/// # Safety
/// The caller owns eight writable bytes starting at field.
unsafe fn write_word(field: *mut u8, value: u64) {
    // SAFETY: No alignment is required. The word uses native byte order.
    unsafe { field.cast::<u64>().write_unaligned(value) }
}

// SAFETY: The caller holds the texture lock and lends the initialized table
// and the texture's disjoint ID and slot fields exclusively.
#[unsafe(no_mangle)]
extern "C" fn pectin_publish_texture(
    table: &mut TextureTable,
    object: *mut c_void,
    id: &mut u64,
    slot: &mut u32,
) -> u64 {
    if *id == 0 {
        *id = table.publish(object);
        *slot = TextureTable::slot(*id) as u32;
    }
    *id
}

// SAFETY: Reject unrelated argument buffer words before taking the lock.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_candidate(id: u64) -> bool {
    TextureTable::candidate(id)
}

// SAFETY: The lock protects the table and the returned object through the caller's retain.
#[unsafe(no_mangle)]
extern "C" fn pectin_find_texture(table: &TextureTable, id: u64) -> *mut c_void {
    table.find(id)
}

// SAFETY: The lock protects the table and both disjoint ivars during final
// release. The object itself is only compared by address.
#[unsafe(no_mangle)]
extern "C" fn pectin_retire_texture(
    table: &mut TextureTable,
    object: *const c_void,
    id: &mut u64,
    slot: &mut u32,
) {
    table.retire(*id, object);
    *slot = 0;
    *id = 0;
}
