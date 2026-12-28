//! Transfer cases from tests/drivers/sdhci_host_test.cpp.
use super::{capacity, internal_clock, transfer, version};

#[test]
fn clock_control() {
    assert_eq!(internal_clock(200_000_000, 0), 0);
    assert_eq!(internal_clock(200_000_000, 200_000_000), 1);
    assert_eq!(internal_clock(200_000_000, 400_000), 0xfa01);
    assert_eq!(internal_clock(250_000_000, 400_000), 0x3941);
    assert_eq!(internal_clock(250_000_000, 1), 0xffc1);

    const BASE: u32 = 250_000_000;
    for hz in (125_000..BASE).step_by(173) {
        let register = internal_clock(BASE, hz);
        let divisor = u64::from((register >> 8) | ((register & 0xc0) << 2));
        assert!(2 * divisor * u64::from(hz) >= u64::from(BASE));
        assert!(2 * (divisor - 1) * u64::from(hz) < u64::from(BASE));
    }
}

#[test]
fn capacities() {
    // Build the 120-bit response in card order, independently of the decoder.
    fn field(words: &mut [u32; 4], bit: usize, width: usize, value: u32) {
        for i in 0..width {
            let pos = bit + i - 8;
            let mask = 1 << (pos % 32);
            let word = &mut words[pos / 32];
            if value & (1 << i) != 0 {
                *word |= mask;
            } else {
                *word &= !mask;
            }
        }
    }

    let mut words = [0; 4];
    field(&mut words, 80, 4, 9);
    field(&mut words, 47, 3, 5);
    for size in 0..4096 {
        field(&mut words, 62, 12, size);
        assert_eq!(
            capacity(words[1], words[2], words[3]),
            512 * 128 * u64::from(size + 1)
        );
    }
    field(&mut words, 126, 2, 1);
    field(&mut words, 48, 22, 65535);
    assert_eq!(version(words[3]), 1);
    assert_eq!(capacity(words[1], words[2], words[3]), 32 << 30);
    field(&mut words, 48, 22, 0x3f_ffff);
    assert_eq!(capacity(words[1], words[2], words[3]), 2 << 40);
}

#[test]
fn block_commands() {
    // Transport values from native/transfer.hpp.
    const PIO: u32 = 0;
    const ADMA: u32 = 1;
    const ADMA_COUNTED: u32 = 2;

    let single = transfer(9, 1, true, false, ADMA_COUNTED);
    assert_eq!(single.command, 0x113a_0011);
    assert_eq!(single.argument, 4608);
    assert_eq!(single.auto_count, 0);
    let write = transfer(5, 1, false, true, PIO);
    assert_eq!(write.command, 0x183a_0000);
    assert_eq!(write.argument, 5);
    let read = transfer(8, 1024, true, true, ADMA_COUNTED);
    assert_eq!(read.command, 0x123a_003b);
    assert_eq!(read.size_count, 0x0400_7200);
    assert_eq!(read.auto_count, 1024);
    assert_eq!(transfer(3, 2, false, false, ADMA).command, 0x193a_0027);
    assert_eq!(transfer(3, 2, true, false, PIO).command, 0x123a_0036);
}
