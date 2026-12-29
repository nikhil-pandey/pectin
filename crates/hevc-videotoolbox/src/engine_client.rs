//! Layout shared by the VideoToolbox provider and decoder in engine.h.
#![forbid(unsafe_code)]

use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

type Object = *mut c_void;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    Skipped,
    Leading,
    Damaged,
    NoReference,
    Unsupported,
    Dead,
    TakenOver,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Info {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub full_range: u32,
}

pub(crate) const HIDDEN: u32 = 1;
pub(crate) const ASYNCHRONOUS: u32 = 2;
pub(crate) const RESET: u32 = 4;
pub(crate) const IN_TIME: u32 = 8;

#[repr(C)]
pub(crate) struct Sand {
    pub base: *const u8,
    pub bytes: usize,
    pub pitch: u32,
    pub chroma: u32,
    pub depth: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
pub(crate) struct Planes {
    pub plane: [*mut MaybeUninit<u8>; 2],
    pub stride: [usize; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Client {
    pub context: Object,
    pub take: unsafe extern "C" fn(Object, Object, &Sand, u32) -> Object,
    pub emit: unsafe extern "C" fn(Object, Object, Status, Object, bool),
    pub software_open: unsafe extern "C" fn(Object, *const c_void) -> Object,
    pub software_give: unsafe extern "C" fn(Object, Object, bool, bool),
    pub software_take: unsafe extern "C" fn(Object, Object, Object, &mut Status) -> Object,
    pub software_close: unsafe extern "C" fn(Object),
    pub note: unsafe extern "C" fn(*const c_char, i32),
}

const _: () = {
    assert!(size_of::<Status>() == 4);
    assert!(size_of::<Info>() == 16 && align_of::<Info>() == 4);
    assert!(offset_of!(Info, full_range) == 12);
    assert!(size_of::<Client>() == 64 && align_of::<Client>() == 8);
    assert!(offset_of!(Client, take) == 8 && offset_of!(Client, emit) == 16);
    assert!(offset_of!(Client, software_open) == 24 && offset_of!(Client, software_give) == 32);
    assert!(offset_of!(Client, software_take) == 40 && offset_of!(Client, software_close) == 48);
    assert!(offset_of!(Client, note) == 56);
    assert!(size_of::<Sand>() == 48 && align_of::<Sand>() == 8);
    assert!(offset_of!(Sand, base) == 0 && offset_of!(Sand, bytes) == 8);
    assert!(offset_of!(Sand, pitch) == 16 && offset_of!(Sand, chroma) == 20);
    assert!(offset_of!(Sand, depth) == 24 && offset_of!(Sand, x) == 28);
    assert!(offset_of!(Sand, y) == 32 && offset_of!(Sand, width) == 36);
    assert!(offset_of!(Sand, height) == 40);
    assert!(size_of::<Planes>() == 32 && align_of::<Planes>() == 8);
    assert!(offset_of!(Planes, plane) == 0 && offset_of!(Planes, stride) == 16);
};
