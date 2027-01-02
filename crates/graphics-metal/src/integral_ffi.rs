//! Synchronous access to the synchronized source and fresh native table.
#![allow(
    unsafe_code,
    reason = "row-bounded pixel and table storage in native/blur.h"
)]

use crate::integral::{self, Coverage, Pixel};
use core::mem::{MaybeUninit, offset_of};
use core::slice;

#[cfg(test)]
mod tests;

const _: () = {
    assert!(size_of::<Coverage>() == 8 && align_of::<Coverage>() == 4);
    assert!(offset_of!(Coverage, low) == 0 && offset_of!(Coverage, high) == 4);
    assert!(size_of::<Pixel>() == 16 && align_of::<Pixel>() == 4);
};

// SAFETY: Sole native/blur.h definition. Both inputs are scalar values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_integral_bytes(width: i32, height: i32) -> usize {
    integral::bytes(width, height)
}

/// # Safety
/// Supply the fresh, exclusively owned float storage sized for this accepted
/// image by pectin_metal_integral_bytes. A non-null base identifies separate
/// synchronized storage with all complete source pixels initialized.
// SAFETY: Sole native/blur.h definition. No pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_integral(
    output: *mut f32,
    base: *const u8,
    length: usize,
    pitch: usize,
    width: usize,
    height: usize,
    half: bool,
    trace: bool,
) -> Coverage {
    let stride = width + 1;
    // SAFETY: Accepted dimensions bound the product. malloc supplies all
    // cells, including the border, with at least float alignment.
    let table = unsafe {
        slice::from_raw_parts_mut(output.cast::<MaybeUninit<Pixel>>(), stride * (height + 1))
    };
    // SAFETY: The caller supplies a separate synchronized source mapping.
    unsafe { build(table, base, length, pitch, width, half, trace) }
}

/// # Safety
/// The output holds complete rows of width + 1 pixels, including the top
/// border. A non-null source must be separate, with all complete pixels
/// readable and initialized through the end of the call.
unsafe fn build(
    table: &mut [MaybeUninit<Pixel>],
    base: *const u8,
    length: usize,
    pitch: usize,
    width: usize,
    half: bool,
    trace: bool,
) -> Coverage {
    let stride = width + 1;
    let bytes = if half { 8 } else { 4 };
    let (previous, rest) = table.split_at_mut(stride);
    previous.fill(MaybeUninit::new([0.0; 4]));
    // SAFETY: Every cell of the top border has just been initialized.
    let mut above = unsafe { previous.assume_init_ref() };
    for (y, row) in rest.chunks_exact_mut(stride).enumerate() {
        let source = match y.checked_mul(pitch) {
            Some(offset) if !base.is_null() && offset < length => {
                let count = width.min((length - offset) / bytes);
                // SAFETY: Borrow only complete pixels, excluding padding
                // and any partial word at the end of the mapped texture.
                unsafe { slice::from_raw_parts(base.add(offset), count * bytes) }
            }
            _ => &[],
        };
        integral::row(source, half, above, row);
        // SAFETY: row writes the left border and every following cell,
        // including cells for which no source pixel was available.
        above = unsafe { row.assume_init_ref() };
    }
    if trace {
        integral::coverage(above)
    } else {
        Coverage::default()
    }
}
