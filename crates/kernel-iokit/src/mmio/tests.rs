//! Page edges, register access and failed replacement from tests/drivers/kpi.cpp
//! at 5a21a21e.
use super::Mapping;
use pectin_kernel_io_pages::IoPages;

#[repr(align(16))]
struct Registers([u8; 32768]);

#[test]
fn io_mapping() {
    assert_eq!(IoPages::covering(0, 16384, 16383).length, 16384);
    assert_eq!(IoPages::covering(1, 16384, 16383).length, 32768);
    assert_eq!(IoPages::covering(u64::MAX, 2, 16383).length, 0);
    assert_eq!(IoPages::covering(0, usize::MAX, 16383).length, 0);

    let mut registers = Registers([0; 32768]);
    let base = registers.0.as_mut_ptr();
    let mut region = Mapping::default();
    assert_eq!(region.bytes, 0);
    assert!(!region.map(0, 0, |_, _| unreachable!()));
    assert!(region.map(0x7ffc, 8, |address, length| {
        assert_eq!(address, 0x4000);
        assert_eq!(length, 32768);
        base as usize
    }));
    // SAFETY: The aligned allocation covers both adjacent 16-bit words
    // and the following 32-bit word across the page boundary.
    unsafe {
        region.write16(0, 9);
        region.write16(2, 2);
        region.write32(4, 0x1234_5678);
        assert_eq!(region.read32(0), 0x2_0009);
        assert_eq!(region.read16(6), 0x1234);
    }
    assert!(!region.map(0x7ffc, 16, |address, length| {
        assert_eq!(address, 0x4000);
        assert_eq!(length, 32768);
        0
    }));
    assert_eq!(region.base, base.wrapping_add(16380));
}
