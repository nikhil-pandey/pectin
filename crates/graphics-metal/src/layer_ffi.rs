//! Read the selected unaligned words of each native layer binding.
#![allow(
    unsafe_code,
    reason = "native/layer.h exports and unaligned encoder records"
)]

use crate::layer::{self, Layer, Point, Source};
use core::mem::{MaybeUninit, offset_of};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Bytes {
    base: *const u8,
    bytes: usize,
}

#[derive(Default)]
#[repr(C)]
struct Arguments {
    slots: [Bytes; 16],
    first: Bytes,
    mask: u32,
}

impl Arguments {
    // Inline bindings shadow buffer slots 0..7. Record those bindings
    // separately in bits 16..23 of the frame diagnostic.
    fn bind(&mut self, index: u32, data: Bytes, immediate: bool) {
        if data.base.is_null() {
            return;
        }
        let Some(slot) = self.slots.get_mut(index as usize) else {
            return;
        };
        if self.first.base.is_null() {
            self.first = data;
        }
        *slot = data;
        self.mask |= 1 << (index + if immediate { 16 } else { 0 });
    }
}

const _: () = {
    assert!(size_of::<Bytes>() == 16 && align_of::<Bytes>() == 8);
    assert!(offset_of!(Bytes, base) == 0 && offset_of!(Bytes, bytes) == 8);
    assert!(size_of::<Arguments>() == 280 && align_of::<Arguments>() == 8);
    assert!(offset_of!(Arguments, slots) == 0 && offset_of!(Arguments, first) == 256);
    assert!(offset_of!(Arguments, mask) == 272);
    assert!(size_of::<Layer>() == 32 && align_of::<Layer>() == 8);
    assert!(offset_of!(Layer, x) == 0 && offset_of!(Layer, y) == 8);
    assert!(offset_of!(Layer, width) == 16 && offset_of!(Layer, height) == 24);
    assert!(size_of::<Point>() == 8 && align_of::<Point>() == 4);
    assert!(offset_of!(Point, x) == 0 && offset_of!(Point, y) == 4);
    assert!(size_of::<Source>() == 48 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, width) == 0 && offset_of!(Source, height) == 8);
    assert!(offset_of!(Source, format) == 16 && offset_of!(Source, x) == 24);
    assert!(offset_of!(Source, y) == 32 && offset_of!(Source, positioned) == 40);
    assert!(offset_of!(Source, offscreen) == 41 && offset_of!(Source, constrained) == 42);
};

/// # Safety
/// Lend the initialized argument collector exclusively for this call.
/// The native encoder retains each binding until its last use.
// SAFETY: Unique native/layer.h definition. Binding pointers are only copied.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_argument(
    args: &mut Arguments,
    index: u32,
    data: Bytes,
    immediate: bool,
) {
    args.bind(index, data, immediate);
}

impl Bytes {
    /// # Safety
    /// For a non-null binding, each requested complete record must be
    /// initialized and readable until the load completes. Padding is unused.
    unsafe fn read<const N: usize>(&self, offset: usize) -> Option<[f32; N]> {
        if self.base.is_null() || offset.checked_add(size_of::<[f32; N]>())? > self.bytes {
            return None;
        }
        // SAFETY: The record fits the binding. Inline bytes and buffer offsets
        // need not have float alignment. No reference to native storage escapes.
        Some(unsafe { self.base.add(offset).cast::<[f32; N]>().read_unaligned() })
    }
}

fn publish<T>(out: &mut MaybeUninit<T>, value: Option<T>) -> bool {
    let Some(value) = value else { return false };
    out.write(value);
    true
}

/// # Safety
/// Lend the first four complete float4 records, if present, and a separate
/// aligned, writable output word for the call.
// SAFETY: Sole native/layer.h color definition. Failed lookups leave the word intact.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_layer_color(bytes: Bytes, out: &mut MaybeUninit<u32>) -> bool {
    // SAFETY: The planner requests at most four consecutive complete float4s.
    publish(out, layer::color(|offset| unsafe { bytes.read(offset) }))
}

/// # Safety
/// Lend the first float4 when complete and a separate aligned, writable point.
// SAFETY: Sole native/layer.h origin definition. Neither binding escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_layer_origin(bytes: Bytes, out: &mut MaybeUninit<Point>) -> bool {
    // SAFETY: The complete float4, when present, is initialized by the caller.
    let values = unsafe { bytes.read(0) };
    publish(out, values.and_then(layer::origin))
}

/// # Safety
/// Supply the float2 at the start of each vertex in every complete candidate
/// stride and a separate aligned, writable rectangle until return.
// SAFETY: Sole native/layer.h quad definition. The encoder owns the bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_layer_quad(
    bytes: Bytes,
    width: usize,
    height: usize,
    out: &mut MaybeUninit<Layer>,
) -> bool {
    let layer = layer::quad(bytes.bytes, width, height, |offset| {
        // SAFETY: The candidate fits four strides. Only the leading float2 is read.
        unsafe { bytes.read(offset) }
    });
    publish(out, layer)
}

// SAFETY: Sole native/layer.h placement definition. All inputs are copied.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_place_layer(
    source: Source,
    width: usize,
    height: usize,
    view: Layer,
) -> Layer {
    source.place(width, height, view)
}
