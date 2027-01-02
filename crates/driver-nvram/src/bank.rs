//! Bank bounds from drivers/nvram/nvram_controller.hpp at 47c71a1b.
#![forbid(unsafe_code)]

pub const fn in_bank(offset: u64, length: u64, size: u64) -> bool {
    length != 0 && offset < size && length <= size - offset
}

// Preserve the controller's compile-time examples.
const _: () = {
    assert!(in_bank(0, 0x4000, 0x4000));
    assert!(in_bank(0x3fff, 1, 0x4000));
    assert!(!in_bank(0, 0, 0x4000));
    assert!(!in_bank(0x4000, 1, 0x4000));
    assert!(!in_bank(1, u64::MAX, 0x4000));
};
