//! Expansion header setup from drivers/gpio/header.cpp at 7c25e93f.
#![allow(
    unsafe_code,
    reason = "Boot-lifetime controller allocation and mapping"
)]

use crate::bus::{self, I2C_VECTOR, SPI_VECTOR};
use crate::console::{Console, HEADER};
use crate::controller::{BOARD, Controller, Object};
use crate::edges::{self, Bank};
use crate::pins::{PIN_COUNT, PULL_UP, Pin};
use crate::{interrupts, publication};
use core::ffi::{c_char, c_void};
use core::sync::atomic::Ordering;
use pectin_kernel_iokit::Mapping;
use pectin_platform_rp1 as rp1;

// SAFETY: 26B131 declarations from kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOLockAlloc() -> Object;
    fn kpi_IOSimpleLockAlloc() -> Object;
    fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
    fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(object: *const c_void, class: *const c_char) -> Object;
    fn kpi_OSObject_release(object: *const c_void);
}

/// A UART startup loan, available after RP1 interrupt setup and before
/// controller publication. It never grants exclusive access to Bank 0.
pub struct Serial<'a> {
    pub uarts: &'a mut u8,
    pub flow: u8,
    pub nub: Object,
    pub enabled: &'a mut u32,
    pub clocks: &'a Mapping,
    bank: &'a Bank,
}

impl Serial<'_> {
    pub fn mux(&self, pin: u32, function: u32, pull_up: bool) {
        self.bank.mux(
            pin,
            function,
            if pull_up { PULL_UP } else { 0 },
            None,
            false,
        );
    }
}

pub struct Startup {
    board: *mut Controller,
    serial: bool,
}

impl Startup {
    pub fn serial(&mut self) -> Option<Serial<'_>> {
        if !core::mem::take(&mut self.serial) {
            return None;
        }
        // SAFETY: Only startup can change the mask and UART selection.
        // Early IRQs use the disjoint edge and bus records, and the
        // already installed mappings stay shared and immutable.
        unsafe {
            let board = self.board;
            Some(Serial {
                uarts: &mut (*board).plan.config.uarts,
                flow: (*board).plan.config.flow,
                nub: (*board).nub,
                enabled: &mut (*board).enabled,
                clocks: &(*board).clocks,
                bank: &(*board).edges.bank,
            })
        }
    }

    /// # Safety
    /// Supply the checked IOService and IOUserClient dispatch slots and
    /// publish only on the serialized startup thread after the UART step.
    pub unsafe fn publish(self, service: &[u32; 4], client: &[u32; 6]) {
        // SAFETY: The single-use handle represents a permanently retained,
        // initialized controller, with the UART loan now ended.
        unsafe { publication::publish(self.board, service, client) }
    }
}

unsafe fn prepare(board: *mut Controller, base: u64) -> bool {
    // SAFETY: This is the enumerated BAR1. Hold the retained node for
    // the boot on a successful cast, and release it only on cast failure.
    unsafe {
        if !rp1::prepare(base) {
            return false;
        }
        let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/rp1-msi".as_ptr());
        if entry.is_null() {
            return false;
        }
        (*board).nub = kpi_OSMetaClassBase_metaCast(entry, c"IOService".as_ptr());
        if (*board).nub.is_null() {
            kpi_OSObject_release(entry);
            return false;
        }
        true
    }
}

unsafe fn route(board: *mut Controller, base: u64) -> bool {
    // SAFETY: Set each handler's permanent lock and argument before
    // enabling its vector. IRQs never access the enabled-mask field.
    unsafe {
        let lock = kpi_IOSimpleLockAlloc();
        (*board).edges.lock = lock;
        (*board).wire.lock = lock;
        (*board).ssi.lock = lock;
        let config = &(*board).plan.config;
        let control = &(*board).edges.bank.control;
        if !config.interrupt_map
            || lock.is_null()
            || control.read32(0x11c) != 0
            || control.read32(0x120) != 0
            || !prepare(board, base)
        {
            return false;
        }
        let nub = (*board).nub;
        let enabled = &mut (*board).enabled;
        interrupts::route(
            nub,
            enabled,
            0,
            edges::interrupt,
            (&raw mut (*board).edges).cast(),
        );
        if config.i2c_hz != 0 {
            interrupts::route(
                nub,
                enabled,
                I2C_VECTOR,
                bus::i2c_irq,
                (&raw mut (*board).wire).cast(),
            );
        }
        if config.spi_hz != [0; 2] {
            interrupts::route(
                nub,
                enabled,
                SPI_VECTOR,
                bus::spi_irq,
                (&raw mut (*board).ssi).cast(),
            );
        }
    }
    true
}

unsafe fn configure(
    board: &mut Controller,
    base: u64,
    plan: &rp1::Header,
    console: *const Console,
) -> bool {
    let bank = &mut board.edges.bank;
    // SAFETY: The startup thread still owns the complete allocation,
    // before any IRQ can observe it. Map all Bank 0 windows before use.
    unsafe {
        let map = |address, bytes| kpi_ml_io_map(address, bytes);
        board.lock = kpi_IOLockAlloc();
        if board.lock.is_null()
            || !bank.control.map(base.wrapping_add(0xd0000), 0x4000, map)
            || !bank.rio.map(base.wrapping_add(0xe0000), 0x4000, map)
            || !bank.pads.map(base.wrapping_add(0xf0000), 0x80, map)
            || !board.clocks.map(base.wrapping_add(0x18000), 0x100, map)
            || bank.control.read32(4) == u32::MAX
        {
            return false;
        }

        board.plan.targets = plan.targets;
        let config = &mut board.plan.config;
        // Copy scalar fields without a freestanding memcpy using XNU's x18.
        config.reserved = plan.config.reserved;
        config.conflict = plan.config.conflict;
        config.bus_clock = plan.config.bus_clock;
        config.i2c_hz = plan.config.i2c_hz;
        config.spi_hz = plan.config.spi_hz;
        config.uarts = plan.config.uarts;
        config.flow = plan.config.flow;
        config.valid = plan.config.valid;
        config.interrupt_map = plan.config.interrupt_map;

        for number in 0..PIN_COUNT {
            let Some(pin) = Pin::new(number) else {
                continue;
            };
            if pin.available(&&*bank)
                || (number < 2 && config.uarts & 2 == 0)
                || (rp1::uart_pins(0, false) & pin.bit() != 0 && (*console).physical == HEADER)
            {
                continue;
            }
            // A firmware owner may be driving a pad independently of pinctrl.
            config.reserve(pin.bit());
        }
        config.resolve();
        board.claims.get_mut().reserved = config.reserved;
        if config.i2c_hz != 0 {
            let wire = &mut board.wire.io;
            if !wire.map(base.wrapping_add(0x74000), 0x1000, map)
                || wire.read32(0xfc) != 0x4457_0140
            {
                config.i2c_hz = 0;
            } else {
                for pin in 2..=3 {
                    bank.mux(pin, 3, PULL_UP, None, false);
                }
            }
        }
        if config.spi_hz != [0; 2] {
            let ssi = &mut board.ssi.io;
            if !ssi.map(base.wrapping_add(0x50000), 0x130, map) || ssi.read32(8) != 0 {
                config.spi_hz = [0; 2];
            } else {
                for (index, hz) in config.spi_hz.iter().enumerate() {
                    if *hz != 0 {
                        bank.mux(8 - index as u32, 5, PULL_UP, Some(true), false);
                    }
                }
                for pin in 9..=11 {
                    bank.mux(pin, 0, 0, None, true);
                }
            }
        }
    }
    true
}

/// # Safety
/// Run on the startup thread with the initialized diagnostics state and
/// bootdev's resolved plan. Retain its immutable firmware target list,
/// including terminated names and verified chip selects, for this boot.
pub unsafe fn setup(plan: &rp1::Header, console: *const Console) -> Option<Startup> {
    if !plan.config.valid || !BOARD.load(Ordering::Acquire).is_null() {
        return None;
    }
    let base = rp1::base();
    if base == 0 || rp1::provider().is_null() {
        return None;
    }
    // SAFETY: XNU provides fresh aligned storage, never released once the
    // board is installed, including on a later partial setup failure. All
    // fields initially accept zero. No class callbacks exist before publish.
    unsafe {
        let board = kpi_IOMallocData(size_of::<Controller>()).cast::<Controller>();
        if board.is_null() {
            return None;
        }
        BOARD.store(board, Ordering::Release);
        board.write_bytes(0, 1);
        if !configure(&mut *board, base, plan, console) {
            return None;
        }
        let serial = route(board, base);
        if !serial {
            (*board).plan.config.uarts = 0;
        }
        Some(Startup { board, serial })
    }
}
