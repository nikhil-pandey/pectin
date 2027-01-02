//! BCM2712 SDIO2 controller and CYW43455 bring-up from drivers/wifi/sdio_bcm2712.cpp at 6a2d43a1.
//! A single worker issues commands. The interrupt filter uses a separate borrow of the register map.
#![forbid(unsafe_code)]

use crate::sdio::{self, CisInfo};
use Bank::{Controller, Gpio, Pins};
use Event::*;

const WL_ON: u32 = 1 << 28;
const PRESENT: u32 = 0x24;
const DAT0: u32 = 1 << 20;
const CLOCK: u32 = 0x2c;
const CONTROL2: u32 = 0x3e;
const LEVEL_1V8: u16 = 8;
const IDENTIFICATION: u32 = 400_000;
const STATUS: u32 = 0x30;
const STATUS_ENABLE: u32 = 0x34;
const SIGNAL_ENABLE: u32 = 0x38;
const CONFIG: u32 = 0x400;
const PIN_SELECT: u32 = 0x444;
const CQ_CAPABILITY: u32 = 0x44c;
const COMMAND_DONE: u32 = 1;
const TRANSFER_DONE: u32 = 2;
const WRITE_READY: u32 = 1 << 4;
const READ_READY: u32 = 1 << 5;
const ERRORS: u32 = 0xffff_8000;
const EVENTS: u32 = ERRORS | COMMAND_DONE | TRANSFER_DONE | READ_READY | WRITE_READY;
const SIGNAL_1V8: u32 = 1 << 24; // CMD5 S18R in the argument and S18A in R4.
const SHORT: u32 = 2 | (1 << 3) | (1 << 4);
const BUSY: u32 = SHORT | 1;
const COMMAND_US: u64 = 100_000;
const PROBE_US: u64 = 3_000_000;

#[derive(Copy, Clone)]
pub(crate) enum Bank {
    Controller,
    Pins,
    Gpio,
}

impl Bank {
    pub(crate) fn range(self) -> (u64, usize) {
        match self {
            Controller => (0x1001100000, 0x600),
            Pins => (0x107d504100, 0x30),
            Gpio => (0x107d508500, 0x40),
        }
    }
}

// Keep formatting and the Darwin variadic stack in the kernel adapter.
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "The original register model discards kernel log arguments"
    )
)]
pub(crate) enum Event {
    Cleanup,
    MappingFailed,
    ResetFailed,
    Power(bool),
    IdentificationClock(u32),
    Inhibited(u32, u32),
    Failed(u32, u32, u32),
    Rejected(u32, u32, u32),
    DmaTimeout(usize, u32),
    BufferTimeout(u32, u32),
    CompletionTimeout(u32),
    InvalidCis(u32, u32),
    EnableTimeout(u32, u8),
    UnexpectedOcr(u32),
    Initial(u32, u32, u32),
    OcrTimeout(u32),
    SwitchFailed(u32),
    Ready(u32, u32),
    MissingSpeed(u8, u32),
    ClockFailed,
    Speed(bool, u8, u8, bool),
    Identity(u32, u16, u16, u16),
    UnexpectedIdentity,
    Configured(bool),
}

pub(crate) trait Bus {
    fn map(&mut self, bank: Bank) -> bool;
    fn read32(&self, bank: Bank, offset: u32) -> u32;
    fn write32(&mut self, bank: Bank, offset: u32, value: u32);
    fn read16(&self, offset: u32) -> u16;
    fn write16(&mut self, offset: u32, value: u16);
    fn now(&self) -> u64;
    fn sleep_ms(&mut self, ms: u32);
    fn delay_us(&mut self, us: u32);
    fn log(&self, event: Event);
    fn allocate_dma(&mut self) -> bool;
    fn release_dma(&mut self);
    #[cfg(target_os = "none")]
    fn prepare_dma(&mut self, size: usize, source: Option<&[u8]>) -> Option<u64>;
    #[cfg(target_os = "none")]
    fn finish_read(&self, buffer: &mut [core::mem::MaybeUninit<u8>]) -> Option<()>;
}

// Each entry contains the register offset, mask, and bits to install.
type Setting = (u32, u32, u32);
const MUX: [[Setting; 2]; 2] = [
    [
        (0x0c, 0xff0f0000, 0x44000000),
        (0x10, 0x0000ffff, 0x00003434),
    ],
    [
        (0x08, 0xff0f0000, 0x11000000),
        (0x0c, 0x0000ffff, 0x00001111),
    ],
];
const PULL: [[Setting; 2]; 2] = [
    [(0x24, 0x03ffc000, 0x02aa0000), (0, 0, 0)],
    [
        (0x14, 0x3f000000, 0x28000000),
        (0x18, 0x0000003f, 0x0000002a),
    ],
];

#[repr(C)]
#[derive(Default)]
pub(crate) struct Host<B> {
    pub(crate) bus: B,
    deadline: u64,
    base_hz: u32,
    last_irq: u32,
    card_detect: u32,
    pin_select: u32,
    capability: u32,
    mux: [u32; 2],
    pull: [u32; 2],
    wl_data: u32,
    wl_direction: u32,
    wl_open_drain: u32,
    pub(crate) device: u16,
    dma: bool,
    pins_configured: bool,
    host_configured: bool,
    d0: bool,
    firmware_probe: bool,
    use_uhs: bool,
}

impl<B: Bus> Host<B> {
    fn replace(&mut self, bank: Bank, offset: u32, mask: u32, bits: u32) -> u32 {
        let old = self.bus.read32(bank, offset);
        self.bus
            .write32(bank, offset, (old & !mask) | (bits & mask));
        old & mask
    }

    pub(crate) fn initialize(&mut self, d0: bool) -> Option<()> {
        self.deadline = self.bus.now().wrapping_add(PROBE_US);
        self.d0 = d0;
        self.use_uhs = true;
        if !self.bus.map(Controller) || !self.bus.map(Pins) || !self.bus.map(Gpio) {
            self.bus.log(MappingFailed);
            return None;
        }
        self.card_detect = self.bus.read32(Controller, CONFIG);
        self.pin_select = self.bus.read32(Controller, PIN_SELECT);
        self.capability = self.bus.read32(Controller, CQ_CAPABILITY);
        self.host_configured = true;
        if !self.reset() {
            self.bus.log(ResetFailed);
            return None;
        }
        for i in 0..2 {
            let (off, mask, value) = MUX[d0 as usize][i];
            self.mux[i] = self.replace(Pins, off, mask, value);
            let (off, mask, value) = PULL[d0 as usize][i];
            if mask != 0 {
                self.pull[i] = self.replace(Pins, off, mask, value);
            }
        }
        self.wl_open_drain = self.replace(Gpio, 0, WL_ON, 0);
        self.wl_data = self.replace(Gpio, 4, WL_ON, WL_ON);
        self.wl_direction = self.replace(Gpio, 8, WL_ON, 0);
        self.pins_configured = true;
        self.bring_up()
    }

    pub(crate) fn shutdown(&mut self) {
        if self.host_configured {
            self.stop();
            self.bus.write32(Controller, CONFIG, self.card_detect);
            self.bus.write32(Controller, PIN_SELECT, self.pin_select);
            self.bus.write32(Controller, CQ_CAPABILITY, self.capability);
        }
        self.bus.release_dma();
        self.dma = false;
        if self.pins_configured {
            // Failed firmware can leave WLAN running. Drop WL_ON before
            // restoring the boot pins, while Bluetooth is still off.
            if self.firmware_probe {
                self.replace(Gpio, 4, WL_ON, 0);
                self.bus.sleep_ms(50);
            }
            self.replace(Gpio, 4, WL_ON, self.wl_data);
            self.replace(Gpio, 8, WL_ON, self.wl_direction);
            self.replace(Gpio, 0, WL_ON, self.wl_open_drain);
            for i in 0..2 {
                let (off, mask, _) = MUX[self.d0 as usize][i];
                self.replace(Pins, off, mask, self.mux[i]);
                let (off, mask, _) = PULL[self.d0 as usize][i];
                if mask != 0 {
                    self.replace(Pins, off, mask, self.pull[i]);
                }
            }
        }
    }

    fn stop(&mut self) {
        self.bus.write32(Controller, SIGNAL_ENABLE, 0);
        self.bus.write32(Controller, STATUS_ENABLE, 0);
        self.bus.write32(Controller, CLOCK, 0);
        self.bus.write16(0x28, 0);
        if !self.reset() {
            self.bus.log(Cleanup);
        }
    }

    fn power_cycle(&mut self) {
        self.stop();
        self.replace(Gpio, 4, WL_ON, 0);
        self.bus.sleep_ms(50);
        self.replace(Gpio, 4, WL_ON, WL_ON);
        self.deadline = self.bus.now().wrapping_add(PROBE_US);
    }

    pub(crate) fn restart(&mut self) -> Option<()> {
        self.power_cycle();
        self.bring_up()
    }

    #[cfg(target_os = "none")]
    pub(crate) fn begin_probe(&mut self) {
        self.firmware_probe = true;
        self.deadline = self.bus.now().wrapping_add(7_000_000);
    }

    fn reset(&mut self) -> bool {
        let bits = self.bus.read32(Controller, CLOCK) & 0x00ff_ffff;
        self.bus.write32(Controller, CLOCK, bits | 1 << 24);
        let start = self.bus.now();
        while self.bus.now().wrapping_sub(start) < COMMAND_US {
            if self.bus.read32(Controller, CLOCK) & (1 << 24) == 0 {
                return true;
            }
            self.bus.delay_us(2);
        }
        false
    }

    fn clock(&mut self, hz: u32) -> bool {
        self.bus.write32(Controller, CLOCK, 0);
        let settings = sdio::clock(self.base_hz, hz);
        if settings == 0 {
            return false;
        }
        self.bus.write32(Controller, CLOCK, settings);
        let start = self.bus.now();
        while self.bus.now().wrapping_sub(start) < COMMAND_US {
            if self.bus.read32(Controller, CLOCK) & 2 != 0 {
                self.bus.write32(Controller, CLOCK, settings | 4);
                return true;
            }
            self.bus.delay_us(2);
        }
        false
    }

    fn wait_irq(&mut self, completion: u32) -> bool {
        let start = self.bus.now();
        while self.bus.now().wrapping_sub(start) < COMMAND_US && self.bus.now() < self.deadline {
            self.last_irq = self.bus.read32(Controller, STATUS);
            if self.last_irq & ERRORS != 0 {
                return false;
            }
            if self.last_irq & completion != 0 {
                self.bus.write32(Controller, STATUS, completion);
                return true;
            }
            self.bus.delay_us(2);
        }
        false
    }

    fn command(&mut self, index: u32, argument: u32, flags: u32, mode: u16) -> Option<u32> {
        let inhibit = if flags == BUSY || flags & 0x20 != 0 {
            3
        } else {
            1
        };
        let start = self.bus.now();
        while self.bus.read32(Controller, PRESENT) & inhibit != 0 {
            if self.bus.now().wrapping_sub(start) >= COMMAND_US || self.bus.now() >= self.deadline {
                self.bus
                    .log(Inhibited(index, self.bus.read32(Controller, PRESENT)));
                return None;
            }
            self.bus.delay_us(2);
        }
        if self.bus.now() >= self.deadline {
            return None;
        }
        self.bus.write32(Controller, STATUS, EVENTS);
        self.bus.write32(Controller, 8, argument);
        self.bus.write32(
            Controller,
            12,
            (index << 24) | (flags << 16) | u32::from(mode),
        );
        if !self.wait_irq(COMMAND_DONE) || (flags == BUSY && !self.wait_irq(TRANSFER_DONE)) {
            self.bus.log(Failed(index, argument, self.last_irq));
            return None;
        }
        let response = if flags != 0 {
            self.bus.read32(Controller, 0x10)
        } else {
            0
        };
        if matches!(index, 52 | 53) && response & 0xcb00 != 0 {
            self.bus.log(Rejected(index, argument, response));
            return None;
        }
        Some(response)
    }

    pub(crate) fn direct(&mut self, arg: u32) -> Option<u32> {
        self.command(52, arg, SHORT, 0)
    }
    pub(crate) fn read(&mut self, function: u32, address: u32) -> Option<u8> {
        Some(self.direct(sdio::direct(false, function, address, 0, false)?)? as u8)
    }
    pub(crate) fn write(&mut self, function: u32, address: u32, value: u8) -> Option<()> {
        self.direct(sdio::direct(true, function, address, value, false)?)?;
        Some(())
    }

    fn cis(&mut self, function: u32) -> Option<CisInfo> {
        let mut pointer = u32::MAX;
        let mut record = CisInfo::default();
        if sdio::cis(function, &mut pointer, &mut record, |arg| self.direct(arg)).is_some() {
            self.bus.log(Identity(
                function,
                record.vendor,
                record.device,
                record.block_size,
            ));
            return Some(record);
        }
        if pointer != u32::MAX {
            self.bus.log(InvalidCis(function, pointer));
        }
        None
    }

    fn block_size(&mut self, function: u32, bytes: u16) -> Option<()> {
        let reg = function * 0x100 + 0x10;
        let [low, high] = bytes.to_le_bytes();
        self.write(0, reg, low)?;
        self.write(0, reg + 1, high)
    }

    pub(crate) fn enable(&mut self, function: u32) -> Option<()> {
        if !(1..=7).contains(&function) {
            return None;
        }
        let bit = 1 << function;
        let enabled = self.read(0, 2)?;
        self.write(0, 2, enabled | bit)?;
        let start = self.bus.now();
        loop {
            let ready = self.read(0, 3)?;
            if ready & bit != 0 {
                return Some(());
            }
            self.bus.sleep_ms(1);
            if self.bus.now() >= self.deadline || self.bus.now().wrapping_sub(start) >= PROBE_US {
                self.bus.log(EnableTimeout(function, ready));
                return None;
            }
        }
    }

    // The card holds DAT0 low after CMD11 until the clock returns at the new level.
    // Delays follow raspberrypi/linux 73f9ff1d14b6117a23b9e089aa1481598ac8eb66, drivers/mmc/core/core.c.
    fn switch_voltage(&mut self) -> Option<()> {
        if self.command(11, 0, SHORT, 0)? & (1 << 19) != 0 {
            return None;
        }
        self.bus.sleep_ms(1);
        if self.bus.read32(Controller, PRESENT) & DAT0 != 0 {
            return None;
        }
        self.bus.write32(Controller, CLOCK, 0);
        self.bus
            .write16(CONTROL2, self.bus.read16(CONTROL2) | LEVEL_1V8);
        if self.bus.read16(CONTROL2) & LEVEL_1V8 == 0 {
            return None;
        }
        self.bus.sleep_ms(10);
        if !self.clock(IDENTIFICATION) {
            return None;
        }
        self.bus.sleep_ms(1);
        (self.bus.read32(Controller, PRESENT) & DAT0 != 0).then_some(())
    }

    fn identify(&mut self, cap: u32) -> Option<u32> {
        let mhz = (cap >> 8) & 0xff;
        let base = if mhz == 0 { 200 } else { mhz }; // sw_sdio fixed clock in the device tree
        self.base_hz = base * 1_000_000;
        self.bus.write32(
            Controller,
            CONFIG,
            (self.card_detect & !(1 << 30)) | (1 << 31),
        );
        self.bus
            .write32(Controller, PIN_SELECT, (self.pin_select & !3) | 2);
        self.bus
            .write32(Controller, CQ_CAPABILITY, (3 << 12) | base);
        self.bus.write32(Controller, SIGNAL_ENABLE, 0);
        self.bus.write32(Controller, STATUS_ENABLE, EVENTS);
        self.bus.write16(0x28, 0x0f00); // 3.3 V, one-bit bus.
        self.bus.write16(CONTROL2, 0);
        if !self.clock(IDENTIFICATION) {
            self.bus.log(IdentificationClock(base));
            return None;
        }
        self.bus.delay_us(200); // At least 74 clocks before CMD0.
        self.command(0, 0, 0, 0)?;
        let initial = self.command(5, 0, 2, 0)?;
        let voltage = sdio::voltage(initial);
        if voltage == 0 {
            self.bus.log(UnexpectedOcr(initial));
            return None;
        }
        self.bus
            .log(Initial(initial, sdio::functions(initial), voltage));
        let start = self.bus.now();
        let offer = if self.use_uhs { SIGNAL_1V8 } else { 0 };
        loop {
            let response = self.command(5, voltage | offer, 2, 0)?;
            if response & (1 << 31) != 0 {
                return Some(response);
            }
            self.bus.sleep_ms(10);
            if self.bus.now().wrapping_sub(start) >= 1_000_000 {
                self.bus.log(OcrTimeout(response));
                return None;
            }
        }
    }

    fn select_card(&mut self, cap: u32, ocr: u32) -> Option<()> {
        let response = self.command(3, 0, SHORT, 0)?;
        let rca = response & 0xffff_0000;
        if response & 0xe000 != 0 || rca == 0 || self.command(7, rca, BUSY, 0)? & 0xfdff_e008 != 0 {
            return None;
        }
        self.bus.log(Ready(ocr, rca >> 16));
        let speed = self.read(0, 0x13);
        let width = speed.and_then(|_| self.read(0, 7));
        let (speed, width) = match (speed, width) {
            (Some(s), Some(w)) if s & 1 != 0 && cap & (1 << 21) != 0 => (s, w),
            _ => {
                self.bus.log(MissingSpeed(speed.unwrap_or(0), cap));
                return None;
            }
        };
        // Pi 5 permits DDR50 as the only UHS timing. See raspberrypi/linux at the
        // revision above, arch/arm64/boot/dts/broadcom/bcm2712-rpi-5-b.dts.
        let revision = self.read(0, 0)?;
        let uhs = self.read(0, 0x14)?;
        let ddr = self.use_uhs && sdio::ddr50(revision, uhs);
        let mode = if ddr { 4 } else { 1 };
        self.write(0, 7, (width & !3) | 2)?;
        self.write(0, 0x13, (speed & !0x0e) | (mode << 1))?;
        self.bus.write32(Controller, CLOCK, 0); // Timing changes require a stopped clock.
        self.bus.write16(0x28, 0x0f06);
        self.bus.write16(
            CONTROL2,
            (self.bus.read16(CONTROL2) & LEVEL_1V8) | u16::from(mode),
        );
        if !self.clock(50_000_000) {
            self.bus.log(ClockFailed);
            return None;
        }
        self.bus
            .log(Speed(ddr, revision, uhs, ocr & SIGNAL_1V8 != 0));
        Some(())
    }

    fn bring_up(&mut self) -> Option<()> {
        let capability = loop {
            self.bus.sleep_ms(150);
            self.bus.log(Power(self.d0));
            let cap = self.bus.read32(Controller, 0x40);
            let ocr = self.identify(cap)?;
            if self.use_uhs && ocr & SIGNAL_1V8 != 0 && self.switch_voltage().is_none() {
                // CMD11 leaves a failed card unusable until power is cycled.
                // Disable further UHS offers for this host, including on restart.
                self.bus
                    .log(SwitchFailed(self.bus.read32(Controller, PRESENT)));
                self.use_uhs = false;
                self.power_cycle();
                continue;
            }
            self.select_card(cap, ocr)?;
            break cap;
        };
        let common = self.cis(0)?;
        let f1 = self.cis(1)?;
        let f2 = self.cis(2)?;
        if !sdio::matches(&common, &f1, &f2) {
            self.bus.log(UnexpectedIdentity);
            return None;
        }
        self.device = if f2.has_identity {
            f2.device
        } else {
            common.device
        };
        self.block_size(1, 64)?;
        self.block_size(2, 512)?;
        self.enable(1)?;
        const ADMA64: u32 = (1 << 19) | (1 << 28);
        let enabled = capability & ADMA64 == ADMA64 && (self.dma || self.bus.allocate_dma());
        self.dma |= enabled;
        self.bus.log(Configured(enabled));
        Some(())
    }
}

#[cfg(target_os = "none")]
use core::mem::MaybeUninit;

#[cfg(target_os = "none")]
pub(crate) enum Payload<'a> {
    Read(&'a mut [MaybeUninit<u8>]),
    Write(&'a [u8]),
}

#[cfg(target_os = "none")]
impl<B: Bus> Host<B> {
    pub(crate) fn transfer(
        &mut self,
        command: sdio::Command,
        block_size: u32,
        data: Payload<'_>,
    ) -> Option<()> {
        let size = match &data {
            Payload::Read(out) => out.len(),
            Payload::Write(bytes) => bytes.len(),
        };
        let plan = sdio::transfer(command, block_size, size, self.dma)?;
        self.execute(&plan, data)
    }

    fn buffer_ready(&mut self, block: usize, event: u32) -> Option<()> {
        if self.wait_irq(event) {
            return Some(());
        }
        self.bus.log(BufferTimeout(block as u32, self.last_irq));
        None
    }

    pub(crate) fn execute(&mut self, plan: &sdio::Transfer, data: Payload<'_>) -> Option<()> {
        self.bus
            .write32(Controller, 4, (plan.blocks << 16) | plan.block_size);
        let control = self.bus.read16(0x28);
        if plan.mode & 1 != 0 {
            let (size, source) = match &data {
                Payload::Read(out) => (out.len(), None),
                Payload::Write(bytes) => (bytes.len(), Some(*bytes)),
            };
            let descriptor = self.bus.prepare_dma(size, source)?;
            self.bus.write16(0x28, control | 0x18); // 64-bit ADMA2.
            self.bus.write32(Controller, 0x58, descriptor as u32);
            self.bus
                .write32(Controller, 0x5c, (descriptor >> 32) as u32);
            self.command(53, plan.argument, SHORT | 0x20, plan.mode)?;
            if !self.wait_irq(TRANSFER_DONE) {
                self.bus.log(DmaTimeout(size, self.last_irq));
                return None;
            }
            if let Payload::Read(out) = data {
                self.bus.finish_read(out)?;
            }
            return Some(());
        }
        self.bus.write16(0x28, control & !0x18);
        self.command(53, plan.argument, SHORT | 0x20, plan.mode)?;
        let block_size = plan.block_size as usize;
        if block_size == 0 {
            return None;
        }
        match data {
            Payload::Read(out) => {
                for (block, bytes) in out.chunks_mut(block_size).enumerate() {
                    self.buffer_ready(block, READ_READY)?;
                    for chunk in bytes.chunks_mut(4) {
                        let word = self.bus.read32(Controller, 0x20);
                        for (index, byte) in chunk.iter_mut().enumerate() {
                            byte.write((word >> (index * 8)) as u8);
                        }
                    }
                }
            }
            Payload::Write(bytes) => {
                for (block, bytes) in bytes.chunks(block_size).enumerate() {
                    self.buffer_ready(block, WRITE_READY)?;
                    for chunk in bytes.chunks(4) {
                        let mut word = 0;
                        for (i, byte) in chunk.iter().enumerate() {
                            word |= u32::from(*byte) << (8 * i);
                        }
                        self.bus.write32(Controller, 0x20, word);
                    }
                }
            }
        }
        if self.wait_irq(TRANSFER_DONE) {
            return Some(());
        }
        self.bus.log(CompletionTimeout(self.last_irq));
        None
    }
}
