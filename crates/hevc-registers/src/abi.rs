//! Register layouts and the driver records in drivers/video/hevcfe.h.

#![forbid(unsafe_code)]

use core::mem::{align_of, offset_of, size_of};
pub(crate) use pectin_hevc_layout::{Buffers, MAX_SIDE, MAX_SLOTS, Sizes, Slot, Status, Window};

pub const MAX_REFS: usize = 16;
pub const PHASE1_WRITES: usize = 6;
pub const PHASE2_WRITES: usize = 80;

#[repr(C)]
pub struct Picture {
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
#[derive(Clone, Copy)]
pub struct Write {
    pub reg: u32,
    pub value: u32,
}

// The service adapter also checks every layout still crossing its boundary.
const _: () = {
    assert!(MAX_SLOTS == 32 && MAX_REFS == 16 && MAX_SIDE == 4096);
    assert!(PHASE1_WRITES == 6 && PHASE2_WRITES == 80);
    assert!(size_of::<Status>() == 4 && align_of::<Status>() == 4);
    assert!(Status::Ok as u32 == 0 && Status::Argument as u32 == 2);
    assert!(
        Status::BitDepth as u32 == 11 && Status::Size as u32 == 12 && Status::Address as u32 == 24
    );
};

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
