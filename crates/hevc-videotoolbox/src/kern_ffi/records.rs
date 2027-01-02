//! V3D client and kernel wire records. Shared with the SDK layout generator.
#![forbid(unsafe_code)]

use core::mem::{align_of, offset_of, size_of};

#[derive(Default)]
#[repr(C)]
pub(crate) struct Client {
    pub(crate) conn: u32,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Buffer {
    pub(crate) handle: u32,
    pub(crate) map: *mut u8,
    pub(crate) size: usize,
    pub(crate) mapped: usize,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Caps {
    pub(crate) version: u32,
    pub(crate) available: u32,
    pub(crate) max_width: u32,
    pub(crate) max_height: u32,
    pub(crate) max_luma: u32,
    pub(crate) max_depth: u32,
    pub(crate) max_sessions: u32,
    pub(crate) reserved: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Open {
    pub(crate) version: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    pub(crate) frames: u32,
    pub(crate) bitstreams: u32,
    pub(crate) frame_bo: [u32; 20],
    pub(crate) bitstream_bo: [u32; 4],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Job {
    pub(crate) version: u32,
    pub(crate) session: u32,
    pub(crate) bitstream: u32,
    pub(crate) bitstream_bytes: u32,
    pub(crate) fifo_entries: u32,
    pub(crate) poc: i32,
    pub(crate) config2: u32,
    pub(crate) segments: u32,
    pub(crate) ref_long: u32,
    pub(crate) frame: u8,
    pub(crate) write_motion: u8,
    pub(crate) has_collocated: u8,
    pub(crate) collocated: u8,
    pub(crate) ref_count: u8,
    pub(crate) log2_ctb: u8,
    pub(crate) reserved: [u8; 2],
    pub(crate) ref_frame: [u8; 16],
    pub(crate) ref_poc: [i32; 16],
}

// Match test_support/layout.rs and the assertions in hevc_uapi.h.
const _: () = {
    assert!(size_of::<Client>() == 4 && align_of::<Client>() == 4);
    assert!(offset_of!(Client, conn) == 0);
    assert!(size_of::<Buffer>() == 32 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, map) == 8);
    assert!(offset_of!(Buffer, size) == 16);
    assert!(offset_of!(Buffer, mapped) == 24);
    assert!(size_of::<Caps>() == 32 && align_of::<Caps>() == 4);
    assert!(offset_of!(Caps, version) == 0);
    assert!(offset_of!(Caps, available) == 4);
    assert!(offset_of!(Caps, max_width) == 8);
    assert!(offset_of!(Caps, max_height) == 12);
    assert!(offset_of!(Caps, max_luma) == 16);
    assert!(offset_of!(Caps, max_depth) == 20);
    assert!(offset_of!(Caps, max_sessions) == 24);
    assert!(offset_of!(Caps, reserved) == 28);
    assert!(size_of::<Open>() == 120 && align_of::<Open>() == 4);
    assert!(offset_of!(Open, version) == 0);
    assert!(offset_of!(Open, width) == 4);
    assert!(offset_of!(Open, height) == 8);
    assert!(offset_of!(Open, depth) == 12);
    assert!(offset_of!(Open, frames) == 16);
    assert!(offset_of!(Open, bitstreams) == 20);
    assert!(offset_of!(Open, frame_bo) == 24);
    assert!(offset_of!(Open, bitstream_bo) == 104);
    assert!(size_of::<Job>() == 124 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, version) == 0);
    assert!(offset_of!(Job, session) == 4);
    assert!(offset_of!(Job, bitstream) == 8);
    assert!(offset_of!(Job, bitstream_bytes) == 12);
    assert!(offset_of!(Job, fifo_entries) == 16);
    assert!(offset_of!(Job, poc) == 20);
    assert!(offset_of!(Job, config2) == 24);
    assert!(offset_of!(Job, segments) == 28);
    assert!(offset_of!(Job, ref_long) == 32);
    assert!(offset_of!(Job, frame) == 36);
    assert!(offset_of!(Job, write_motion) == 37);
    assert!(offset_of!(Job, has_collocated) == 38);
    assert!(offset_of!(Job, collocated) == 39);
    assert!(offset_of!(Job, ref_count) == 40);
    assert!(offset_of!(Job, log2_ctb) == 41);
    assert!(offset_of!(Job, reserved) == 42);
    assert!(offset_of!(Job, ref_frame) == 44);
    assert!(offset_of!(Job, ref_poc) == 60);
};
