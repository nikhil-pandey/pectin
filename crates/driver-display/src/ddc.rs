//! BCM2712 EDID reads and SCDC writes. Controller addresses and status
//! policy from drivers/display/bus_contract.hpp at 89c628d3.

#![forbid(unsafe_code)]

pub mod discovery;

use crate::edid;
use core::mem::MaybeUninit;
use pectin_kernel_io_pages::IoPages;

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

const QUALIFIER: u32 = 0x80;
const SELECTOR: u32 = 0x30;
const FORMAT: u32 = 0x50;
pub(crate) const WINDOW: usize = 0x58;

// BCM2712 brcm,brcmstb-i2c controller windows. The disabled nodes name
// 97,500 Hz but do not guarantee a live clock.
const BASES: [u64; 2] = [0x107d508200, 0x107d508280];

const _: () = {
    assert!(QUALIFIER.is_power_of_two() && SELECTOR != 0 && QUALIFIER & SELECTOR == 0);
    assert!(DONE.is_power_of_two() && REJECTED.is_power_of_two() && DONE != REJECTED);
    assert!(complete(0x43) && complete(0x03) && !complete(0x47));
    assert!(FORMAT as usize + size_of::<u32>() <= WINDOW);
    assert!(BASES[0] == 0x107d508200 && BASES[1] == 0x107d508280 && WINDOW == 0x58);
};

const fn complete(status: u32) -> bool {
    status & (DONE | REJECTED) == DONE
}

// BSC occupies the low control bit with transfer direction. Preserve the
// controller's selector bits only if the clock qualifier is already set.
fn transfer_clock(control: u32) -> u32 {
    QUALIFIER
        | if control & QUALIFIER != 0 {
            control & SELECTOR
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
                return complete(self.status);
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
    bus.write(FORMAT, 0x40);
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
    bus.write(FORMAT, 0x40);
    let payload = u32::from(reg) | (u32::from(value) << 8);
    let ok = controller.phase(0xa8, payload, 2, 0);
    bus.write(COMMAND, 0);
    ok
}

// EDID discovery and SCDC programming use the same controller on a port.
pub fn pages(port: u32) -> Option<IoPages> {
    let base = *BASES.get(port as usize)?;
    Some(IoPages::covering(base, WINDOW, 16383))
}

pub fn scdc<B: Bus>(
    port: u32,
    offset: u8,
    value: u8,
    map: impl FnOnce(&IoPages) -> Option<B>,
) -> bool {
    let Some(pages) = pages(port) else {
        return false;
    };
    map(&pages).is_some_and(|bus| write(&bus, offset, value, None))
}
