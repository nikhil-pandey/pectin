//! Whole-page I/O mappings from kernel/runtime/vma2_kpi.hpp.
#![no_std]
#![forbid(unsafe_code)]

#[derive(Default)]
#[repr(C)]
pub struct IoPages {
    pub start: u64,
    pub length: u64,
    pub displacement: u64,
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<IoPages>() == 24 && align_of::<IoPages>() == 8);
    assert!(offset_of!(IoPages, start) == 0 && offset_of!(IoPages, length) == 8);
    assert!(offset_of!(IoPages, displacement) == 16);
};

impl IoPages {
    pub fn covering(physical: u64, bytes: usize, mask: u64) -> Self {
        let Some(offset) = (bytes as u64).checked_sub(1) else {
            return Self::default();
        };
        let Some(last_byte) = physical.checked_add(offset) else {
            return Self::default();
        };
        let start = physical & !mask;
        let last = last_byte | mask;
        Self {
            start,
            // A range rounded to the full address space wraps to zero, which map rejects.
            length: (last - start).wrapping_add(1),
            displacement: physical & mask,
        }
    }
}
