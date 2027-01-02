//! Unaligned CPU texture access. The device owns each mapping and validates
//! standalone texels before calling the row operations in native/pixels.h.
#![allow(
    unsafe_code,
    reason = "Metal plug-in entry points and unaligned row access"
)]

use crate::pixels::{self, Format, Pixel};
use crate::transfer::BlockSize;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Format>() == 7 && align_of::<Format>() == 1);
    assert!(offset_of!(Format, block) == 0 && offset_of!(Format, bytes) == 2);
    assert!(offset_of!(Format, pvrtc) == 3 && offset_of!(Format, decoded) == 4);
    assert!(offset_of!(Format, texel) == 5 && offset_of!(Format, readable) == 6);
};

// SAFETY: Sole native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_block(format: usize) -> BlockSize {
    Format::new(format).block
}

// SAFETY: These native/pixels.h projections take and return copied values.
#[unsafe(no_mangle)]
extern "C" fn pectin_pvrtc(format: usize) -> bool {
    Format::new(format).pvrtc
}

// SAFETY: Unique native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_compressed(format: usize) -> bool {
    Format::new(format).block.width > 1
}

// SAFETY: Unique native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_decoded_format(format: usize) -> usize {
    Format::new(format).decoded.into()
}

// SAFETY: Unique native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_texel_format(format: usize) -> usize {
    Format::new(format).texel.into()
}

// SAFETY: Unique native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_bpp(format: usize) -> usize {
    Format::new(format).bytes.into()
}

// SAFETY: Unique native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_can_read(format: usize) -> bool {
    Format::new(format).readable
}

// SAFETY: Sole native/pixels.h entry with copied scalars. Format block
// dimensions are positive, including the uncompressed 1 x 1 case.
#[unsafe(no_mangle)]
extern "C" fn pectin_blocks(extent: usize, side: usize) -> usize {
    if side == 0 { 0 } else { extent.div_ceil(side) }
}

// SAFETY: Sole native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_same_block(a: usize, b: usize) -> bool {
    Format::new(a).same_block(&Format::new(b))
}

// SAFETY: Sole native/pixels.h entry with copied scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_bilerp(a: u32, b: u32, c: u32, d: u32, x: u32, y: u32) -> u32 {
    pixels::bilerp([a, b, c, d], x, y)
}

impl Pixel {
    /// # Safety
    /// The pixel must be readable for the selected storage width and initialized.
    pub(crate) unsafe fn load(self, address: *const u8, mask: Option<u8>) -> u32 {
        // SAFETY: The caller bounds one texel. The original row reader uses
        // a single word for all formats outside the 1, 2 and 8 byte cases.
        let raw = unsafe {
            match self.bytes {
                1 => u64::from(address.read()),
                2 => u64::from(address.cast::<u16>().read_unaligned()),
                8 => address.cast::<u64>().read_unaligned(),
                _ => u64::from(address.cast::<u32>().read_unaligned()),
            }
        };
        self.decode(raw, mask)
    }

    /// # Safety
    /// The selected texel must be writable for the duration of the store.
    pub(crate) unsafe fn store(self, address: *mut u8, color: u32) {
        let raw = self.encode(color);
        // SAFETY: Exactly one pixel fits and the mapping can be unaligned.
        unsafe {
            match self.bytes {
                1 => address.write(raw as u8),
                2 => address.cast::<u16>().write_unaligned(raw as u16),
                8 => address.cast::<u64>().write_unaligned(raw),
                _ => address.cast::<u32>().write_unaligned(raw as u32),
            }
        }
    }

    fn row_offset(self, x: usize) -> usize {
        let stride = match self.bytes {
            1 | 2 | 8 => self.bytes,
            _ => 4,
        };
        x * stride
    }
}

/// # Safety
/// The native caller bounds the selected pixel and any planar coverage byte.
/// The two mappings are readable and initialized for these accesses.
// SAFETY: Unique native/pixels.h definition. No row address escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_read_pixel(
    row: *const u8,
    alpha: *const u8,
    x: usize,
    format: usize,
) -> u32 {
    let pixel = Pixel::new(format);
    let coverage = if pixel.planar() && !alpha.is_null() {
        // SAFETY: The caller checked alpha coverage for this column.
        Some(unsafe { alpha.add(x).read() })
    } else {
        None
    };
    // SAFETY: The complete texel is contained in the supplied row.
    unsafe { pixel.load(row.add(pixel.row_offset(x)), coverage) }
}

/// # Safety
/// The addressed texel in the native row is writable for this call.
// SAFETY: Unique native/pixels.h definition. No row address escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_write_pixel(row: *mut u8, x: usize, format: usize, color: u32) {
    let pixel = Pixel::new(format);
    // SAFETY: The native caller bounds the entire output texel.
    unsafe { pixel.store(row.add(pixel.row_offset(x)), color) }
}

#[cfg(test)]
mod tests;
