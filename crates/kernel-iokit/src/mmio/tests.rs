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

// Polling cases from tests/drivers/platform_host_test.cpp at 52d928b2.
#[test]
fn polling_deadlines() {
    use core::cell::Cell;
    let ticks = Cell::new(0u64);
    let now = || ticks.get();
    let delay = |us| ticks.set(ticks.get() + u64::from(us));
    assert!(super::wait_until(0, 0, now, || true, delay));
    assert!(!super::wait_until(20, 5, now, || false, delay));
    assert_eq!(ticks.get(), 20);
    assert!(super::wait_until(10, 5, now, || ticks.get() == 30, delay));
}
