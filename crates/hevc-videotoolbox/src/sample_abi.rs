//! Flexible array headers shared by the engine and the provider.
#![forbid(unsafe_code)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use core::sync::atomic::AtomicU32;

pub(crate) const MAX_SETS: usize = 48;

#[repr(C)]
pub(crate) struct Sets {
    pub(crate) refs: AtomicU32,
    pub(crate) count: u32,
    pub(crate) layers: u32,
    pub(crate) key: [u16; MAX_SETS],
    pub(crate) nal: [*const u8; MAX_SETS],
    pub(crate) size: [usize; MAX_SETS],
    pub(crate) data: [u8; 0],
}

#[repr(C)]
pub(crate) struct Kept {
    pub(crate) refs: AtomicU32,
    pub(crate) next: *mut Kept,
    pub(crate) number: u64,
    pub(crate) kind: u32,
    pub(crate) broken: bool,
    pub(crate) reset: bool,
    pub(crate) disposable: bool,
    pub(crate) temporal: u32,
    pub(crate) joins: bool,
    pub(crate) length: u32,
    pub(crate) sets: *mut Sets,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    pub(crate) full_range: u32,
    pub(crate) left: u32,
    pub(crate) top: u32,
    pub(crate) given: u64,
    pub(crate) done: bool,
    pub(crate) status: i32,
    pub(crate) image: *mut c_void,
    pub(crate) later: *mut Kept,
    pub(crate) size: usize,
    pub(crate) data: [u8; 0],
}

const _: () = {
    assert!(MAX_SETS == 48);
    assert!(size_of::<AtomicU32>() == 4 && align_of::<AtomicU32>() == 4);
    assert!(size_of::<Sets>() == 880 && align_of::<Sets>() == 8);
    assert!(offset_of!(Sets, refs) == 0);
    assert!(offset_of!(Sets, count) == 4);
    assert!(offset_of!(Sets, layers) == 8);
    assert!(offset_of!(Sets, key) == 12);
    assert!(offset_of!(Sets, nal) == 112);
    assert!(offset_of!(Sets, size) == 496);
    assert!(offset_of!(Sets, data) == 880);
    assert!(size_of::<Kept>() == 120 && align_of::<Kept>() == 8);
    assert!(offset_of!(Kept, refs) == 0);
    assert!(offset_of!(Kept, next) == 8);
    assert!(offset_of!(Kept, number) == 16);
    assert!(offset_of!(Kept, kind) == 24);
    assert!(offset_of!(Kept, broken) == 28);
    assert!(offset_of!(Kept, reset) == 29);
    assert!(offset_of!(Kept, disposable) == 30);
    assert!(offset_of!(Kept, temporal) == 32);
    assert!(offset_of!(Kept, joins) == 36);
    assert!(offset_of!(Kept, length) == 40);
    assert!(offset_of!(Kept, sets) == 48);
    assert!(offset_of!(Kept, width) == 56);
    assert!(offset_of!(Kept, height) == 60);
    assert!(offset_of!(Kept, depth) == 64);
    assert!(offset_of!(Kept, full_range) == 68);
    assert!(offset_of!(Kept, left) == 72);
    assert!(offset_of!(Kept, top) == 76);
    assert!(offset_of!(Kept, given) == 80);
    assert!(offset_of!(Kept, done) == 88);
    assert!(offset_of!(Kept, status) == 92);
    assert!(offset_of!(Kept, image) == 96);
    assert!(offset_of!(Kept, later) == 104);
    assert!(offset_of!(Kept, size) == 112);
    assert!(offset_of!(Kept, data) == 120);
};
