//! Decoder availability and IOMMU completion policy.
#![forbid(unsafe_code)]

#[repr(C)]
pub struct Health {
    pub suitable: bool,
    pub healthy: bool,
}

pub fn telemetry(revision: u32, millicelsius: u32, throttled: u32) -> Health {
    let suitable = revision & (1 << 23) != 0 && (revision >> 12) & 15 == 4;
    Health {
        suitable,
        healthy: suitable && (1..75_000).contains(&millicelsius) && throttled & 0xffff == 0,
    }
}

// The bus has already issued the request and the barrier. A delayed
// wake-up is harmless if the hardware completed. Sample time before each read.
#[cfg(target_arch = "aarch64")]
pub fn flush(
    request: u32,
    busy: u32,
    expected: u32,
    mut read: impl FnMut() -> u32,
    mut usec: impl FnMut() -> u64,
) -> bool {
    let start = usec();
    loop {
        let late = usec().wrapping_sub(start) >= 50;
        let value = read();
        if value & !(busy | request) != expected {
            return false;
        }
        if value & busy == 0 {
            return value == expected;
        }
        if late {
            return false;
        }
    }
}
