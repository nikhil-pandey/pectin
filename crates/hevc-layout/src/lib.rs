//! SAND columns, decoder scratch space and DMA windows.

#![no_std]
#![forbid(unsafe_code)]

pub const MAX_SIDE: u32 = 4096;
pub const MAX_SLOTS: usize = 32;

#[repr(u32)]
pub enum Status {
    Ok = 0,
    Argument = 2,
    BitDepth = 11,
    Size = 12,
    Address = 24,
}

#[derive(Default)]
#[repr(C)]
pub struct Sizes {
    pub columns: u32,
    pub column_height: u32,
    pub luma_pitch: u32,
    pub chroma_offset: u32,
    pub output: u32,
    pub motion_pitch: u32,
    pub motion: u32,
    pub prediction: u32,
    pub coefficients: u32,
    pub fifo: u32,
    pub bitstream: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Window {
    pub iova: u64,
    pub size: u64,
}

impl Window {
    pub fn fits(&self, need: u64) -> bool {
        self.iova.is_multiple_of(64)
            && (0x10000..1 << 32).contains(&self.iova)
            && self.size != 0
            && self.size >= need
            && self.size <= (1 << 32) - self.iova
    }

    // Both windows have already been checked against the 32-bit address space.
    pub fn apart(&self, other: &Self) -> bool {
        self.iova + self.size <= other.iova || other.iova + other.size <= self.iova
    }

    pub fn base(&self) -> u32 {
        (self.iova >> 6) as u32
    }
}

#[repr(C)]
pub struct Slot {
    pub luma: Window,
    pub chroma: Window,
    pub motion: Window,
}

#[repr(C)]
pub struct Buffers {
    pub fifo: Window,
    pub bitstream: Window,
    pub prediction: Window,
    pub coefficients: Window,
    pub luma_pitch: u32,
    pub chroma_pitch: u32,
    pub motion_pitch: u32,
    pub slot: [Slot; MAX_SLOTS],
}

#[cfg(test)]
mod outputs;
#[cfg(test)]
mod tests;

const PAGE: u32 = 16384;
const STRIPE_BYTES: u32 = 128;
const MAX_LUMA: u32 = 8_912_896;

pub fn stripe_samples(depth: u32) -> u32 {
    if depth == 8 { 128 } else { 96 }
}

// Keep the freestanding pectin_hevc_open stores in the caller. Copying the
// 44-byte result from a temporary can pull in a memcpy that uses XNU's x18.
#[cfg_attr(target_os = "none", inline(always))]
pub fn sizes(width: u32, height: u32, depth: u32) -> Result<Sizes, Status> {
    if !matches!(depth, 8 | 10) {
        return Err(Status::BitDepth);
    }
    if !(16..=MAX_SIDE).contains(&width)
        || !(16..=MAX_SIDE).contains(&height)
        || width * height > MAX_LUMA
    {
        return Err(Status::Size);
    }

    // Each stripe stores all its luma rows before its chroma rows.
    let stripe = stripe_samples(depth);
    let columns = width.div_ceil(stripe);
    let padded_width = columns * stripe;
    let rows = height.next_multiple_of(16);
    let lines = rows + rows / 2;
    let pitch = lines * STRIPE_BYTES;
    let motion_pitch = padded_width.next_multiple_of(64);
    let samples = padded_width * rows;
    let prediction = samples * 3 / 8;
    let coefficients = samples * 3 / 2;

    // Reserve 12 bits per sample through 2^20, then four or five bits per sample.
    const FIRST: u32 = 1 << 20;
    let bitstream = if samples <= FIRST {
        coefficients
    } else {
        FIRST * 3 / 2 + (samples - FIRST) / 8 * if depth == 8 { 4 } else { 5 }
    };

    Ok(Sizes {
        columns,
        column_height: lines,
        luma_pitch: pitch,
        chroma_offset: rows * STRIPE_BYTES,
        output: columns * pitch,
        motion_pitch,
        motion: motion_pitch * 4 * height.div_ceil(64),
        prediction: prediction.next_multiple_of(PAGE),
        coefficients: coefficients.next_multiple_of(PAGE),
        fifo: 8192 * 8,
        bitstream: bitstream.next_multiple_of(PAGE),
    })
}
