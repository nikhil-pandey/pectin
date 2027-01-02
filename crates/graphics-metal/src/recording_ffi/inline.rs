//! WindowServer encoder ivar layout, shared with the signed bundle fixture.
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
pub(super) struct InlineData {
    pub(super) length: usize,
    pub(super) capacity: usize,
    pub(super) large: *mut u8,
    pub(super) local: [MaybeUninit<u8>; 512],
}

const _: () = {
    assert!(size_of::<InlineData>() == 536 && align_of::<InlineData>() == 8);
    assert!(offset_of!(InlineData, length) == 0);
    assert!(offset_of!(InlineData, capacity) == 8);
    assert!(offset_of!(InlineData, large) == 16);
    assert!(offset_of!(InlineData, local) == 24);
};
