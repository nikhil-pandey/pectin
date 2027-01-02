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
    const EMPTY: Self = Self {
        start: 0,
        length: 0,
        displacement: 0,
    };

    pub const fn covering(physical: u64, bytes: usize, mask: u64) -> Self {
        let Some(offset) = (bytes as u64).checked_sub(1) else {
            return Self::EMPTY;
        };
        let Some(last_byte) = physical.checked_add(offset) else {
            return Self::EMPTY;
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

// The compile-time cases from tests/drivers/kpi.cpp use 16 KiB Darwin pages.
const _: () = {
    const MASK: u64 = 16_384 - 1;
    assert!(IoPages::covering(0, 16_384, MASK).length == 16_384);
    assert!(IoPages::covering(1, 16_384, MASK).length == 32_768);
    assert!(IoPages::covering(u64::MAX, 2, MASK).length == 0);
    assert!(IoPages::covering(0, usize::MAX, MASK).length == 0);
};
