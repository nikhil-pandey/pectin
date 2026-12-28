//! DesignWare SCL timing from drivers/i2c/designware.hpp at fa7c578.
#![forbid(unsafe_code)]

#[repr(C)]
pub struct Timing {
    pub hcnt: u32,
    pub lcnt: u32,
    pub spklen: u32,
    pub sda_hold: u32,
}

pub fn compute(clock: u32, fast: bool) -> Timing {
    // Preserve the native 32-bit round-up, including wrap near u32::MAX.
    let (bus_hz, high_percent) = if fast { (400_000, 36) } else { (100_000, 43) };
    let period = clock.wrapping_add(bus_hz - 1) / bus_hz;
    let high = period * high_percent / 100;
    let low = period - high;
    let spklen = if clock >= 100_000_000 { 10 } else { 2 };
    // Account for the spike filter and internal synchronization delays.
    let overhead = spklen + 7;
    Timing {
        hcnt: if high > overhead { high - overhead } else { 6 },
        lcnt: if low > 1 { low - 1 } else { 8 },
        spklen,
        sda_hold: (clock / 3_333_333).max(1), // approximately 300 ns
    }
}
