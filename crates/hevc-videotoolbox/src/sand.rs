//! SAND column layout and conversion to 420v and x420 pixel buffers.
#![forbid(unsafe_code)]

use crate::neon;
use core::mem::MaybeUninit;
use core::num::NonZeroUsize;

const ROW: usize = 128;
const PACKED_SAMPLES: usize = 96;

#[repr(C)]
pub(super) struct Geometry {
    pub pitch: u32,
    pub chroma: u32,
    pub depth: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub(super) struct Band {
    input_offset: usize,
    pub output_offset: usize,
    pub output_size: usize,
    stride: NonZeroUsize,
}

impl Geometry {
    /// Check the entire visible rectangle even when converting a smaller band.
    pub fn bands(&self, bytes: usize, stride: [usize; 2], from: u32, to: u32) -> Option<[Band; 2]> {
        let (samples, bytes_per_sample) = match self.depth {
            8 => (ROW, 1),
            10 => (PACKED_SAMPLES, 2),
            _ => return None,
        };
        if self.width == 0
            || self.width > 8192
            || self.height > 8192
            || self.x > 8192
            || self.y > 8192
            || (self.x | self.y | self.width | self.height | from | to) & 1 != 0
            || from >= to
            || to > self.height
        {
            return None;
        }
        let line = self.width as usize * bytes_per_sample;
        let last = (self.x + self.width - 1) as usize / samples * self.pitch as usize;
        let rows = (self.y + self.height) as usize;
        let chroma = self.chroma as usize;
        if rows * ROW > chroma
            || chroma + rows * (ROW / 2) > self.pitch as usize
            || last + chroma + rows * (ROW / 2) > bytes
        {
            return None;
        }

        let band = |plane: usize, base: usize| {
            let stride = NonZeroUsize::new(stride[plane])?;
            if stride.get() < line {
                return None;
            }
            let lines = (to - from) as usize >> plane;
            let output_offset = stride.get().checked_mul(from as usize >> plane)?;
            // The last row can end exactly at a guard page, without stride padding.
            let output_size = stride.get().checked_mul(lines - 1)?.checked_add(line)?;
            if output_offset.checked_add(output_size)? > isize::MAX as usize {
                return None;
            }
            Some(Band {
                input_offset: base + (((self.y + from) as usize >> plane) * ROW),
                output_offset,
                output_size,
                stride,
            })
        };
        Some([band(0, 0)?, band(1, chroma)?])
    }

    /// Read the decoder's 128-byte columns in display row order.
    pub fn convert(&self, band: &Band, src: &[u8], dst: &mut [MaybeUninit<u8>]) -> Option<()> {
        let (samples, bytes) = if self.depth == 8 {
            (ROW, 1)
        } else {
            (PACKED_SAMPLES, 2)
        };
        let end = (self.x + self.width) as usize;
        for (row, mut out) in dst.chunks_mut(band.stride.get()).enumerate() {
            let mut at = self.x as usize;
            while at < end {
                let start = band.input_offset + row * ROW + at / samples * self.pitch as usize;
                let column = src.get(start..)?.first_chunk::<ROW>()?;
                let offset = at % samples;
                let n = (samples - offset).min(end - at);
                let (target, rest) = out.split_at_mut_checked(n * bytes)?;
                if self.depth == 8 {
                    target.write_copy_of_slice(column.get(offset..)?.get(..target.len())?);
                } else if let Some(full) = target.first_chunk_mut::<192>() {
                    neon::unpack(column, full);
                } else {
                    let mut unpacked = [MaybeUninit::uninit(); 192];
                    neon::unpack(column, &mut unpacked);
                    target.copy_from_slice(unpacked.get(offset * 2..)?.get(..target.len())?);
                }
                out = rest;
                at += n;
            }
        }
        Some(())
    }
}
