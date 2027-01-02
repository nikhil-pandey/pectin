//! Synchronous native/bitmap.h calls. Color and coverage mappings may
//! overlap, so keep their raw pointers and access only the requested texels.
#![allow(unsafe_code, reason = "Metal bitmap mappings and native exports")]

use crate::bitmap::{Bitmap, Clip, Coverage, Scale, over};
use crate::layer::Layer;
use crate::pixels::Pixel;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Clip>() == 32 && align_of::<Clip>() == 8);
    assert!(offset_of!(Clip, left) == 0 && offset_of!(Clip, top) == 8);
    assert!(offset_of!(Clip, right) == 16 && offset_of!(Clip, bottom) == 24);
};

/// # Safety
/// Lend the initialized descriptor exclusively. Its storage is not accessed.
// SAFETY: Unique native/bitmap.h definition for clipping dimensions.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_bitmap_bounds(bitmap: &mut Bitmap) -> bool {
    bitmap.bounds()
}

/// # Safety
/// The caller guarantees readable, initialized texels and mask samples
/// within the declared mappings, with x below the required coverage width.
pub(crate) unsafe fn read(
    src: Bitmap,
    pixel: Pixel,
    alpha: Coverage,
    required: usize,
    x: usize,
    y: usize,
) -> u32 {
    let mask = if pixel.planar() {
        alpha.row(y, required).map(|row| {
            // SAFETY: The row has at least required bytes, including x.
            unsafe { alpha.base.add(row + x).read() }
        })
    } else {
        None
    };
    // SAFETY: Callers check the row and pitch before sampling.
    unsafe { pixel.load(src.base.add(src.pitch * y + x * pixel.bytes), mask) }
}

/// # Safety
/// The pixel must fit in the destination mapping. Partial opacity with
/// blending enabled requires an initialized destination texel.
unsafe fn paint(dst: Bitmap, pixel: Pixel, x: usize, y: usize, color: u32, blend: bool) {
    if blend && color >> 24 == 0 {
        return;
    }
    // SAFETY: The clipped span fits the mapping, including the last pixel.
    let address = unsafe { dst.base.add(dst.pitch * y + x * pixel.bytes) };
    let value = if blend && color >> 24 != 255 {
        // SAFETY: The destination supplies this background for blending.
        over(color, unsafe { pixel.load(address, None) })
    } else {
        color
    };
    // SAFETY: This is the same bounded texel.
    unsafe { pixel.store(address, value) }
}

/// # Safety
/// Lend a writable row of width RGB triples and readable initialized
/// source and coverage mappings for all samples used in this row.
// SAFETY: Unique native/bitmap.h diagnostic entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_rgb_row(
    output: *mut u8,
    src: Bitmap,
    alpha: Coverage,
    width: usize,
    height: usize,
    y: usize,
) {
    // SAFETY: The native caller lends the input mappings and complete RGB row.
    unsafe { rgb_row(output, src, alpha, width, height, y) }
}

/// # Safety
/// Supply initialized source and coverage mappings and a writable row of
/// at least `width` RGB triples.
unsafe fn rgb_row(
    output: *mut u8,
    src: Bitmap,
    alpha: Coverage,
    width: usize,
    height: usize,
    y: usize,
) {
    let Some(scale) = Scale::new(src, width, height) else {
        return;
    };
    let pixel = Pixel::new(src.format);
    if src.base.is_null()
        || pixel.bytes > 8
        || src.width > src.pitch / pixel.bytes
        || output.is_null()
        || width > isize::MAX as usize / 3
        || y >= height
    {
        return;
    }
    // A diagnostic may read the first complete row of a truncated image.
    // Check the taps we actually read without changing the scale.
    let row = scale.row(y);
    let last = if scale.direct { row.first } else { row.second };
    if last >= src.length / src.pitch {
        return;
    }
    for x in 0..width {
        let color = scale.color(x, row, |col, line| {
            // SAFETY: Both axes fit the validated source, including the mask.
            unsafe { read(src, pixel, alpha, src.width, col, line) }
        });
        let [b, g, r, _] = color.to_le_bytes();
        // SAFETY: The output row holds width complete RGB triples.
        unsafe { output.add(x * 3).cast::<[u8; 3]>().write([r, g, b]) };
    }
}

/// # Safety
/// The bounded destination must be writable, with any background for
/// partial blending initialized and readable through return.
// SAFETY: Unique native/bitmap.h fill entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fill(dst: Bitmap, area: Layer, value: u32, blend: bool) {
    // SAFETY: The native caller lends the bounded, writable mapping.
    unsafe { fill(dst, area, value, blend) }
}

/// # Safety
/// Supply a writable destination, initialized where blending reads it.
unsafe fn fill(dst: Bitmap, area: Layer, value: u32, blend: bool) {
    if blend && value >> 24 == 0 {
        return;
    }
    let Some(span) = dst.fill_span(area) else {
        return;
    };
    let pixel = Pixel::new(dst.format);
    for y in span.y {
        for x in span.x.clone() {
            // SAFETY: fill_span bounds the entire write against pitch and length.
            unsafe { paint(dst, pixel, x, y, value, blend) };
        }
    }
}

/// # Safety
/// Lend live, stable mappings of the declared sizes. All sampled pixels
/// and coverage must be initialized, including backgrounds for blending.
/// The destination must allow writes through the supplied pointer.
// SAFETY: Unique native/bitmap.h compositor entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_composite(
    dst: Bitmap,
    src: Bitmap,
    alpha: Coverage,
    layer: Layer,
    clip: Clip,
    blend: bool,
) {
    // SAFETY: The native caller keeps the inputs and writable destination live.
    unsafe { composite(dst, src, alpha, layer, clip, blend) }
}

/// # Safety
/// All mappings must cover their declared sizes. Supply initialized samples,
/// masks and any blended background and allow writes to the destination.
unsafe fn composite(
    mut dst: Bitmap,
    mut src: Bitmap,
    alpha: Coverage,
    layer: Layer,
    clip: Clip,
    blend: bool,
) {
    if !dst.bounds() || !src.bounds() {
        return;
    }
    let Some(span) = dst.blit_span(&layer, clip) else {
        return;
    };
    let Some(scale) = Scale::new(src, layer.width, layer.height) else {
        return;
    };
    let copy = scale.direct
        && !blend
        && alpha.base.is_null()
        && dst.format == 80
        && matches!(src.format, 80 | 81);
    let required = if scale.direct {
        span.x.end - layer.x
    } else {
        src.width
    };
    let source = Pixel::new(src.format);
    let target = Pixel::new(dst.format);
    for y in span.y {
        let row = scale.row(y - layer.y);
        if copy {
            let offset = src.pitch * row.first + 4 * (span.x.start - layer.x);
            let out = dst.pitch * y + 4 * span.x.start;
            // SAFETY: Direct BGRA spans have matching widths and complete
            // rows. Raw copy also permits overlapping views of one mapping.
            unsafe { core::ptr::copy(src.base.add(offset), dst.base.add(out), 4 * span.x.len()) };
            continue;
        }
        for x in span.x.clone() {
            let color = scale.color(x - layer.x, row, |col, line| {
                // SAFETY: Clipping bounds direct samples. Scale clamps both
                // taps to complete rows and columns for a filtered sample.
                unsafe { read(src, source, alpha, required, col, line) }
            });
            // SAFETY: The entire clipped destination span fits a complete row.
            unsafe { paint(dst, target, x, y, color, blend) };
        }
    }
}

#[cfg(test)]
mod tests;
