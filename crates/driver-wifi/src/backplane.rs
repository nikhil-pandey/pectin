//! F1 backplane windows, F2 FIFO and radio clocks from drivers/wifi/
//! cyw43455_firmware.cpp and wifi_cyw43455.cpp at e15c9aa1.
#![forbid(unsafe_code)]

use crate::control::BLOCK;
use crate::sdio::{self, BACKPLANE_ADDRESS, Command, Cores, WINDOW_BYTES};
use crate::sdio_ffi::Radio;
use crate::sdio_host::{Bus, Payload};
use core::ops::Range;

use crate::sdio::BASE;
pub(crate) const CLOCK_CSR: u32 = 0x1000e;

// The native owner initializes only the invalid window sentinel and zeros
// the core records. Rebuilding ControlLink after power loss invalidates both.
#[repr(C)]
pub(crate) struct Card {
    pub(super) window: u32,
    pub(super) cores: Cores,
}

pub(crate) struct Backplane<'a> {
    pub(crate) host: &'a mut Radio,
    pub(crate) card: &'a mut Card,
}

impl Payload<'_> {
    fn section(&mut self, range: Range<usize>) -> Option<Payload<'_>> {
        match self {
            Payload::Read(out) => Some(Payload::Read(out.get_mut(range)?)),
            Payload::Write(bytes) => Some(Payload::Write(bytes.get(range)?)),
        }
    }

    fn writing(&self) -> bool {
        matches!(self, Payload::Write(_))
    }
    fn len(&self) -> usize {
        match self {
            Payload::Read(out) => out.len(),
            Payload::Write(bytes) => bytes.len(),
        }
    }
}

impl Backplane<'_> {
    pub(crate) fn read32(&mut self, address: u32) -> Option<u32> {
        if address & 3 != 0 {
            return None;
        }
        sdio::read_word(
            address,
            &mut self.card.window,
            self.host,
            &mut Radio::direct,
            &mut Radio::word,
        )
    }

    pub(crate) fn write32(&mut self, address: u32, value: u32) -> Option<()> {
        self.transfer(address, Payload::Write(&value.to_le_bytes()))
    }

    // A failed window change leaves the cache invalid. A failed data
    // transfer retains the last fully programmed window.
    #[inline(never)]
    pub(crate) fn transfer(&mut self, mut address: u32, mut data: Payload<'_>) -> Option<()> {
        if address & 3 != 0 || data.len() & 3 != 0 {
            return None;
        }
        let mut position = 0;
        while position < data.len() {
            let offset = address & (WINDOW_BYTES - 1);
            let room = (WINDOW_BYTES - offset) as usize;
            let mut count = (data.len() - position).min(room);
            let blocks_mode = count >= 64;
            if blocks_mode {
                count &= !63;
            }
            sdio::select(
                address,
                &mut self.card.window,
                self.host,
                &mut Radio::direct,
            )?;
            let command = Command {
                write: data.writing(),
                function: 1,
                address: BACKPLANE_ADDRESS | offset,
                increment: true,
                blocks_mode,
            };
            self.host
                .transfer(command, 64, data.section(position..position + count)?)?;
            position += count;
            address = address.wrapping_add(count as u32);
        }
        Some(())
    }

    pub(crate) fn fifo(&mut self, mut data: Payload<'_>) -> Option<()> {
        sdio::select(BASE, &mut self.card.window, self.host, &mut Radio::direct)?;
        let write = data.writing();
        let total = data.len();
        let blocks = total & !(BLOCK as usize - 1);
        let mut address = BACKPLANE_ADDRESS;
        if blocks != 0 {
            let command = Command {
                write,
                function: 2,
                address,
                increment: write,
                blocks_mode: true,
            };
            self.host
                .transfer(command, BLOCK, data.section(0..blocks)?)?;
            if write {
                address = address.wrapping_add(blocks as u32);
            }
        }
        if total > blocks {
            let command = Command {
                write,
                function: 2,
                address,
                increment: write,
                blocks_mode: false,
            };
            self.host
                .transfer(command, 0, data.section(blocks..total)?)?;
        }
        Some(())
    }

    pub(crate) fn request_alp(&mut self) -> Option<()> {
        const OFF: u8 = 0x20;
        const REQUEST: u8 = 8;
        const READY: u8 = 0x40;
        self.host.write(1, CLOCK_CSR, OFF | REQUEST)?;
        let start = self.host.bus.now();
        loop {
            let clock = self.host.read(1, CLOCK_CSR)?;
            if clock & 0x3f != (OFF | REQUEST) {
                return None;
            }
            if clock & READY != 0 {
                self.host.write(1, CLOCK_CSR, OFF | 1)?;
                self.host.bus.delay_us(65);
                return Some(());
            }
            self.host.bus.delay_us(50);
            if self.host.bus.now().wrapping_sub(start) >= 15_000 {
                return None;
            }
        }
    }

    pub(crate) fn enumerate(&mut self, erom: u32) -> Option<()> {
        sdio::cores(
            &mut self.card.cores,
            &mut self.card.window,
            erom,
            self.host,
            Radio::direct,
            Radio::word,
        )
    }

    fn force_ht(&mut self) -> Option<()> {
        self.host.write(1, CLOCK_CSR, 0x10)?;
        let start = self.host.bus.now();
        loop {
            if self.host.read(1, CLOCK_CSR)? & 0xc0 == 0xc0 {
                return self.host.write(1, CLOCK_CSR, 0x12);
            }
            self.host.bus.sleep_ms(1);
            if self.host.bus.now().wrapping_sub(start) >= 1_000_000 {
                return None;
            }
        }
    }

    pub(crate) fn enable_fifo(&mut self, sdio: u32) -> Option<()> {
        self.force_ht()?;
        self.write32(sdio + 0x48, 4 << 16)?; // SDPCM version
        self.host.enable(2)?;
        self.write32(sdio + 0x24, 0xf0 | (1 << 29))?;
        self.host.write(1, 0x10008, 8) // Device 02d0:4345 uses an eight-word F2 watermark.
    }
}

const IO_CONTROL: u32 = 0x408;
const RESET: u32 = 0x800;
const CLOCK: u32 = 1;
const FORCED: u32 = CLOCK | 2;
const CPU_HALT: u32 = 0x20;
pub(crate) const TCM_BASE: u32 = 0x198000;

impl Backplane<'_> {
    fn assert_reset(&mut self, wrapper: u32, before: u32, during: u32) -> Option<()> {
        if self.read32(wrapper + RESET)? & 1 == 0 {
            self.write32(wrapper + IO_CONTROL, FORCED | before)?;
            self.read32(wrapper + IO_CONTROL)?;
            self.write32(wrapper + RESET, 1)?;
            self.host.bus.delay_us(15);
            let start = self.host.bus.now();
            while self.read32(wrapper + RESET)? & 1 == 0 {
                self.host.bus.delay_us(10);
                if self.host.bus.now().wrapping_sub(start) >= 300 {
                    return None;
                }
            }
        }
        self.write32(wrapper + IO_CONTROL, FORCED | during)?;
        self.read32(wrapper + IO_CONTROL)?;
        Some(())
    }

    fn reset_cr4(&mut self, wrapper: u32, before: u32, halt: u32) -> Option<()> {
        self.assert_reset(wrapper, before, halt)?;
        for _ in 0..50 {
            if self.read32(wrapper + RESET)? & 1 == 0 {
                self.write32(wrapper + IO_CONTROL, CLOCK | halt)?;
                let state = self.read32(wrapper + IO_CONTROL)?;
                return (state & (CLOCK | CPU_HALT) == (CLOCK | halt)).then_some(());
            }
            self.write32(wrapper + RESET, 0)?;
            self.host.bus.delay_us(50);
        }
        None
    }

    pub(crate) fn halt(&mut self) -> Option<()> {
        if self.card.cores.d11_count == 0 {
            return None;
        }
        let sleep = self.host.read(1, 0x1001f)?;
        if sleep & 1 == 0 {
            self.host.write(1, 0x1001f, sleep | 1)?;
        }
        let wrapper = self.card.cores.arm_cr4.wrapper;
        let io = self.read32(wrapper + IO_CONTROL)?;
        self.reset_cr4(wrapper, io & CPU_HALT, CPU_HALT)
    }

    pub(crate) fn reset_phy(&mut self, index: u32) -> Option<()> {
        let wrapper = self.card.cores.d11.get(index as usize)?.wrapper;
        if wrapper == 0 {
            return None;
        }
        self.assert_reset(wrapper, 8 | 4, 4)
    }

    pub(crate) fn tcm_size(&mut self) -> Option<u32> {
        let cr4 = self.card.cores.arm_cr4.registers;
        let cap = self.read32(cr4 + 4)?;
        let banks = (cap & 15) + ((cap >> 4) & 15);
        let mut total = 0;
        for bank in 0..banks {
            self.write32(cr4 + 0x40, bank)?;
            let info = self.read32(cr4 + 0x44)?;
            total += ((info & 0x7f) + 1) * if info & 0x200 != 0 { 1024 } else { 8192 };
        }
        (total <= 0x400000).then_some(total)
    }

    pub(crate) fn release(&mut self, vector: u32) -> Option<()> {
        self.write32(self.card.cores.sdio.registers + 0x20, u32::MAX)?;
        self.write32(0, vector)?;
        if self.read32(0)? != vector {
            return None;
        }
        self.reset_cr4(self.card.cores.arm_cr4.wrapper, CPU_HALT, 0)
    }
}
