//! DW APB SSI transfer sequencing from drivers/spi/ssi.hpp.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

#[repr(u32)]
pub enum Register {
    Control = 0x00,
    Enable = 0x08,
    SlaveEnable = 0x10,
    BaudRate = 0x14,
    TxThreshold = 0x18,
    RxThreshold = 0x1c,
    Status = 0x28,
    InterruptMask = 0x2c,
    RawInterrupt = 0x34,
    ClearInterrupt = 0x48,
    DmaControl = 0x4c,
    Data = 0x60,
}

use Register::*;

pub trait Bus {
    fn read(&self, reg: Register) -> u32;
    fn write(&self, reg: Register, value: u32);
    fn time(&self, delta: u64) -> u64;
    fn wait(&self, mask: u32, remaining: u64);
    fn select(&self, on: bool);
}

pub fn divisor(source: u32, limit: u32) -> u32 {
    if limit == 0 || source == 0 {
        return 0;
    }
    let n = ((source - 1) / limit).wrapping_add(2) & !1;
    if n <= 65534 { n } else { 0 }
}

pub fn exchange(
    bus: &impl Bus,
    source: u32,
    limit: u32,
    mode: u32,
    cs: u32,
    tx: &[u8],
    rx: &mut [MaybeUninit<u8>],
) -> bool {
    let div = divisor(source, limit);
    let count = tx.len() as u32;
    if div == 0 || mode > 3 || cs > 1 || count == 0 || bus.read(Status) & 1 != 0 {
        return false;
    }

    bus.write(Enable, 0);
    bus.write(TxThreshold, 0);
    bus.write(RxThreshold, 0);
    bus.write(InterruptMask, 0);
    bus.write(DmaControl, 0);
    // Verify either DFS or DFS_32 while disabled, before asserting chip select.
    let mode_bits = mode << 6;
    bus.write(Control, mode_bits | 7 | (7 << 16));
    let configured = bus.read(Control);
    if configured != mode_bits | 7 && configured != mode_bits | (7 << 16) {
        return false;
    }
    bus.write(BaudRate, div);
    bus.write(SlaveEnable, 1 << cs);
    bus.read(ClearInterrupt);
    bus.write(Enable, 1);
    bus.select(true);

    // GPIO chip select stays asserted across FIFO gaps. A nonzero divisor
    // requires a nonzero source clock.
    let duration = u64::from(count)
        .wrapping_mul(8_000_000)
        .wrapping_mul(u64::from(div))
        / u64::from(source);
    let end = bus.time(10_000).wrapping_add(duration);
    let mut sent = 0;
    let mut got = 0;
    let ok = loop {
        let status = bus.read(Status);
        if status & 0x60 != 0 || bus.read(RawInterrupt) & 0x0e != 0 {
            break false;
        }
        if got == count && status & 1 == 0 {
            break true;
        }
        let mut progress = false;
        if status & 8 != 0 && got < sent {
            let Some(slot) = rx.get_mut(got as usize) else {
                break false;
            };
            slot.write(bus.read(Data) as u8);
            got += 1;
            progress = true;
        }
        if status & 2 != 0 && sent < count && sent - got < 4 {
            let Some(&byte) = tx.get(sent as usize) else {
                break false;
            };
            bus.write(Data, u32::from(byte));
            sent += 1;
            progress = true;
        }
        if !progress && got < sent {
            let now = bus.time(0);
            if now >= end {
                break false;
            }
            bus.wait(0x1e, end - now); // RXFIM | RXOIM | RXUIM | TXOIM
        }
        if bus.time(0) >= end {
            break false;
        }
    };
    bus.write(InterruptMask, 0);
    bus.select(false);
    bus.write(Enable, 0);
    bus.write(SlaveEnable, 0);
    ok
}
