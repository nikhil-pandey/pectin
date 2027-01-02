//! BCM2712 EDID reads and SCDC writes. The native adapter supplies MMIO and the timer.

#![forbid(unsafe_code)]

pub mod discovery;

use crate::edid;
use core::mem::MaybeUninit;

pub trait Bus {
    fn write(&self, register: u32, value: u32);
    fn read(&self, register: u32) -> u32;
    fn now(&self) -> u64;
    fn delay(&self, us: u32);
}

const CONTROL: u32 = 0x28;
const COMMAND: u32 = 0x2c;
const REPLY_BYTES: usize = 0x50 - 0x30;
const _: () = assert!(REPLY_BYTES == 32 && REPLY_BYTES.is_multiple_of(size_of::<u32>()));
const RESTART: u32 = 1 << 6;
const HOLD: u32 = 1 << 4;
const DONE: u32 = 2;
const REJECTED: u32 = 4;

// BSC occupies the low control bit with transfer direction. Preserve the
// controller's selector bits only if the clock qualifier is already set.
fn transfer_clock(control: u32) -> u32 {
    0x80 | if control & 0x80 != 0 {
        control & 0x30
    } else {
        0
    }
}

struct Controller<'a, B> {
    bus: &'a B,
    clock: u32,
    status: u32,
}

impl<B: Bus> Controller<'_, B> {
    fn phase(&mut self, address: u32, payload: u32, count: u32, after: u32) -> bool {
        let bus = self.bus;
        bus.write(0, address);
        if address & 1 == 0 {
            bus.write(4, payload);
        }
        bus.write(0x24, count);
        bus.write(CONTROL, self.clock | (address & 1));
        bus.write(COMMAND, 1 | after);
        let began = bus.now();
        self.status = 0;
        for _ in 0..1500 {
            if bus.now().wrapping_sub(began) >= 30_000 {
                break;
            }
            self.status = bus.read(COMMAND);
            if self.status & DONE != 0 {
                return self.status & REJECTED == 0;
            }
            bus.delay(20);
        }
        false
    }
}

fn read(
    bus: &impl Bus,
    offset: u32,
    clock: u32,
    mut receive: impl FnMut(u32),
) -> Option<(bool, u32)> {
    // Four 128-byte EDID blocks, addressed in pairs. A fixed 32-byte
    // controller reply must fit entirely within the requested block.
    if clock & 1 != 0 || offset >= 512 || offset % 128 > 96 {
        return None;
    }
    let mut controller = Controller {
        bus,
        clock,
        status: 0,
    };
    bus.write(COMMAND, 0);
    bus.write(0x50, 0x40);
    let segment = offset / 256;
    let mut hold = RESTART;
    if segment != 0 {
        hold |= HOLD;
        let selected = controller.phase(0x60, segment, 1, hold);
        bus.write(COMMAND, if selected { hold } else { 0 });
        if !selected {
            return Some((false, controller.status));
        }
    }
    let mut ok = controller.phase(0xa0, offset & 255, 1, hold);
    if ok {
        bus.write(COMMAND, hold);
        ok = controller.phase(0xa1, 0, 32, 0);
        if ok {
            for i in 0..8 {
                receive(bus.read(0x30 + 4 * i));
            }
        }
    }
    bus.write(COMMAND, 0);
    Some((ok, controller.status))
}

#[repr(u8)]
pub enum Reply {
    NoAnswer,
    Edid,
    NotEdid,
    Unavailable,
}

// A raw controller request supplies the clock word and owns any recovery.
// A presence probe reads the live clock and clears a failed request again.
pub fn probe(
    bus: &impl Bus,
    offset: u32,
    selected: Option<u32>,
    out: Option<&mut [MaybeUninit<u8>; REPLY_BYTES]>,
    last: Option<&mut MaybeUninit<u32>>,
) -> Reply {
    let Some(out) = out else {
        return Reply::Unavailable;
    };
    let clock = selected.unwrap_or_else(|| transfer_clock(bus.read(CONTROL)));
    let mut header = [0; 8];
    let mut prefix = header.iter_mut();
    let mut bytes = out.iter_mut();
    let result = read(bus, offset, clock, |word| {
        for byte in word.to_le_bytes() {
            if let Some(slot) = bytes.next() {
                slot.write(byte);
            }
            if let Some(slot) = prefix.next() {
                *slot = byte;
            }
        }
    });
    let Some((ok, status)) = result else {
        return Reply::Unavailable;
    };
    if let Some(last) = last {
        last.write(status);
    }
    if !ok {
        if selected.is_none() {
            bus.write(COMMAND, 0);
        }
        Reply::NoAnswer
    } else if header == edid::HEADER {
        Reply::Edid
    } else {
        Reply::NotEdid
    }
}

pub fn write(bus: &impl Bus, reg: u8, value: u8, selected: Option<u32>) -> bool {
    let clock = selected.unwrap_or_else(|| transfer_clock(bus.read(CONTROL)));
    if clock & 1 != 0 {
        return false;
    }
    let mut controller = Controller {
        bus,
        clock,
        status: 0,
    };
    bus.write(COMMAND, 0);
    bus.write(0x50, 0x40);
    let payload = u32::from(reg) | (u32::from(value) << 8);
    let ok = controller.phase(0xa8, payload, 2, 0);
    bus.write(COMMAND, 0);
    ok
}

// Use the same 16 KiB page plan and 0x58-byte controller aperture for
// the live transmitter and its scripted SCDC transfers.
pub fn scdc<B: Bus>(
    base: u64,
    offset: u8,
    value: u8,
    map: impl FnOnce(&pectin_kernel_io_pages::IoPages) -> Option<B>,
) -> bool {
    let pages = pectin_kernel_io_pages::IoPages::covering(base, 0x58, 16383);
    map(&pages).is_some_and(|bus| write(&bus, offset, value, None))
}
