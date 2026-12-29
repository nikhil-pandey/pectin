//! Shared layouts from drivers/video/hevcfe.h and media/hevc/lib/hevcfe.h.

#![forbid(unsafe_code)]

use core::mem::{align_of, offset_of, size_of};

pub(crate) const MAX_REFS: usize = 16;
pub(crate) const MAX_SLOTS: usize = 32;
pub(crate) const MAX_SIDE: u32 = 4096;
#[cfg(not(feature = "library"))]
pub(crate) const PHASE1_WRITES: usize = 6;
#[cfg(not(feature = "library"))]
pub(crate) const PHASE2_WRITES: usize = 80;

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

#[repr(C)]
pub(crate) struct Picture {
    pub serial: u64,
    pub poc: i32,
    pub slot: u8,
    pub shown: u8,
    pub irap: u8,
    pub write_motion: u8,
    pub has_collocated: u8,
    pub collocated: u8,
    pub ref_count: u8,
    pub ref_slot: [u8; MAX_REFS],
    pub ref_poc: [i32; MAX_REFS],
    pub ref_long: u32,
    pub segments: u32,
    pub commands: u32,
    pub config2: u32,
    pub width: u16,
    pub height: u16,
    pub ctb_rows: u16,
    pub depth: u8,
    pub log2_ctb: u8,
}

#[repr(C)]
pub(crate) struct Window {
    pub iova: u64,
    pub size: u64,
}

#[repr(C)]
pub(crate) struct Slot {
    pub luma: Window,
    pub chroma: Window,
    pub motion: Window,
}

#[repr(C)]
pub(crate) struct Buffers {
    pub fifo: Window,
    pub bitstream: Window,
    pub prediction: Window,
    pub coefficients: Window,
    pub luma_pitch: u32,
    pub chroma_pitch: u32,
    pub motion_pitch: u32,
    pub slot: [Slot; MAX_SLOTS],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Write {
    pub reg: u32,
    pub value: u32,
}

// Matched by the C assertions in tests/hevc/commands_layout.c.
macro_rules! layout {
    ($ty:ty, $size:literal, $align:literal, $($field:ident = $offset:literal),+ $(,)?) => {
        const _: () = {
            assert!(size_of::<$ty>() == $size);
            assert!(align_of::<$ty>() == $align);
            $(assert!(offset_of!($ty, $field) == $offset);)+
        };
    };
}

layout!(
    Sizes,
    44,
    4,
    columns = 0,
    column_height = 4,
    luma_pitch = 8,
    chroma_offset = 12,
    output = 16,
    motion_pitch = 20,
    motion = 24,
    prediction = 28,
    coefficients = 32,
    fifo = 36,
    bitstream = 40
);
layout!(
    Picture,
    128,
    8,
    serial = 0,
    poc = 8,
    slot = 12,
    shown = 13,
    irap = 14,
    write_motion = 15,
    has_collocated = 16,
    collocated = 17,
    ref_count = 18,
    ref_slot = 19,
    ref_poc = 36,
    ref_long = 100,
    segments = 104,
    commands = 108,
    config2 = 112,
    width = 116,
    height = 118,
    ctb_rows = 120,
    depth = 122,
    log2_ctb = 123
);
layout!(Window, 16, 8, iova = 0, size = 8);
layout!(Slot, 48, 8, luma = 0, chroma = 16, motion = 32);
layout!(
    Buffers,
    1616,
    8,
    fifo = 0,
    bitstream = 16,
    prediction = 32,
    coefficients = 48,
    luma_pitch = 64,
    chroma_pitch = 68,
    motion_pitch = 72,
    slot = 80
);
layout!(Write, 8, 4, reg = 0, value = 4);
