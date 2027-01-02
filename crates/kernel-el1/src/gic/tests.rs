//! Register assertions from interrupts() in tests/cpu/platform.c at 15eaedfa.
//! tests/cpu/device_memory.c probes absent banks through the EL1 entry points.

use super::{interface, local, redeliver, shared};
use crate::irq::{Owner, claim_locally, owner_of};
use core::cell::Cell;

#[test]
fn interrupts() {
    let mut bank = [0u32; 1024];
    const UNTOUCHED: u32 = 0x5555_5555;
    for count in (32..=1024).step_by(32) {
        bank.fill(UNTOUCHED);
        shared(count, |word, value| bank[word] = value);
        assert_eq!(bank[0], 3);
        assert_eq!(bank[0x80 / 4], UNTOUCHED);
        for line in 32..1024 {
            let enabled = line < count as usize;
            assert_eq!(
                bank[0x80 / 4 + line / 32],
                if enabled { u32::MAX } else { UNTOUCHED }
            );
            assert_eq!(
                bank[0x400 / 4 + line / 4],
                if enabled { 0xa0a0_a0a0 } else { UNTOUCHED }
            );
            assert_eq!(
                bank[0x800 / 4 + line / 4],
                if enabled { 0x0101_0101 } else { UNTOUCHED }
            );
        }
    }
    shared(u32::MAX, |word, value| bank[word] = value);
    assert_eq!(bank[0x100 / 4], UNTOUCHED);
    assert_eq!(bank[0x800 / 4 + 256], UNTOUCHED);

    local(|word, value| bank[word] = value);
    let cpu = [const { Cell::new(0) }; 8];
    interface(|| cpu[0].get(), |word, value| cpu[word].set(value));
    assert_eq!(bank[0x80 / 4], u32::MAX);
    assert_eq!(bank[0x100 / 4], 0x0800_ffff);
    assert_eq!(cpu[0].get(), 1);
    assert_eq!(cpu[1].get(), 0xf0);
    assert_eq!(cpu[2].get(), 0);

    assert!(claim_locally(false, 40) && owner_of(false, 40) == Owner::Early);
    assert!(!claim_locally(true, 40) && claim_locally(true, 27));
    assert!(owner_of(true, 27) == Owner::Clock && owner_of(false, 27) == Owner::Clock);
    for id in 1020..=1023 {
        assert!(owner_of(true, id) == Owner::Spurious);
    }

    // Keep the byte and word views separate so the access widths are checked.
    let mut bytes = [0u8; 4096];
    for id in 0..=1019 {
        if id == 27 {
            continue;
        }
        let token = (id | ((id % 8) << 10)) as u32;
        assert!(owner_of(true, token) == Owner::Redeliver);
        redeliver(
            token,
            |word, value| bank[word] = value,
            |offset, value| bytes[offset] = value,
        );
        if id < 16 {
            assert_eq!(bytes[0xf20 + id], 1 << (id % 8));
        } else {
            assert_eq!(bank[0x200 / 4 + id / 32], 1 << (id % 32));
        }
    }
}
