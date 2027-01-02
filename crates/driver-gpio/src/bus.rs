//! RP1 I²C1 and SPI0 adapters from drivers/gpio/header.cpp at a31741f9.
#![allow(
    unsafe_code,
    reason = "Mapped DesignWare registers and IOService interrupt handlers"
)]

use crate::controller::{
    self, BAD_ARGUMENT, EdgeGuard, IO_ERROR, NO_DEVICE, Object, Reply, Request,
};
use crate::interrupts;
use core::cell::UnsafeCell;
use core::mem::offset_of;
use pectin_driver_i2c::transaction as i2c;
use pectin_driver_spi::ssi as spi;
use pectin_kernel_iokit::Mapping;

const I2C_VECTOR: u32 = 9;
const SPI_VECTOR: u32 = 10;

#[repr(C)]
struct Bus {
    io: Mapping,
    lock: Object,
    pending: UnsafeCell<bool>,
}

const _: () = {
    assert!(size_of::<Bus>() == 32 && align_of::<Bus>() == 8);
    assert!(offset_of!(Bus, io) == 0 && offset_of!(Bus, lock) == 16);
    assert!(offset_of!(Bus, pending) == 24);
};

impl Bus {
    fn read(&self, offset: usize) -> u32 {
        // SAFETY: The typed drivers supply aligned word offsets in the
        // retained I²C (0x1000) or SSI (0x130) register window.
        unsafe { self.io.read32(offset) }
    }

    fn write(&self, offset: usize, value: u32) {
        // SAFETY: These aligned device words are outside Rust allocations.
        // The bus interrupt can also clear its controller's interrupt mask.
        unsafe { self.io.write_shared_device32(offset, value) }
    }

    fn wait(&self, mask_offset: usize, raw_offset: usize, mask: u32, remaining_us: u64) {
        let deadline = controller::deadline(remaining_us.wrapping_mul(1000));
        let pending = self.pending.get();
        let result = {
            // SAFETY: Only a routed bus waits. Routing requires a live
            // edge lock, held across the flag clear and enrollment.
            let guard = unsafe { EdgeGuard::client(self.lock) };
            // SAFETY: The same lock guards the interrupt's flag store.
            unsafe { pending.write(false) };
            self.write(mask_offset, mask);
            if self.read(raw_offset) & mask != 0 {
                self.write(mask_offset, 0);
                return;
            }
            guard.enroll(pending.cast(), 0, deadline)
        };
        controller::block(result);
        // SAFETY: Retake the same boot-lifetime lock after every enrollment,
        // including when XNU did not block. The transfer still owns the bus.
        let _guard = unsafe { EdgeGuard::client(self.lock) };
        self.write(mask_offset, 0);
    }

    unsafe fn interrupt(&self, mask_offset: usize, vector: u32) {
        // SAFETY: Registration retains this mapping and the shared simple
        // lock. The IRQ is the only setter of this bus's pending flag.
        unsafe {
            let guard = EdgeGuard::interrupt(self.lock);
            self.write(mask_offset, 0);
            let pending = self.pending.get();
            pending.write(true);
            interrupts::acknowledge(vector);
            guard.wake(pending.cast());
        }
    }
}

// SAFETY: The native controller routes each vector with its own permanent
// bus as the handler argument after installing the shared edge lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_i2c_irq(_: Object, argument: Object, _: Object, _: i32) {
    // SAFETY: This is the I²C1 mapping and its routed vector.
    unsafe {
        (*argument.cast::<Bus>()).interrupt(i2c::Register::InterruptMask as usize, I2C_VECTOR)
    }
}

// SAFETY: SPI0 supplies its own permanent bus after installing the lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_spi_irq(_: Object, argument: Object, _: Object, _: i32) {
    // SAFETY: This is the SPI0 mapping and its routed vector.
    unsafe {
        (*argument.cast::<Bus>()).interrupt(spi::Register::InterruptMask as usize, SPI_VECTOR)
    }
}

struct Wire<'a> {
    bus: &'a Bus,
    enabled: bool,
}

impl i2c::Bus for Wire<'_> {
    fn read(&self, reg: i2c::Register) -> u32 {
        self.bus.read(reg as usize)
    }

    fn write(&self, reg: i2c::Register, value: u32) {
        self.bus.write(reg as usize, value);
    }

    fn time(&self, delta: u64) -> u64 {
        controller::time_us(delta)
    }

    fn wait(&self, mask: u32, remaining: u64) {
        if self.enabled {
            self.bus.wait(
                i2c::Register::InterruptMask as usize,
                i2c::Register::RawInterrupt as usize,
                mask,
                remaining,
            );
        }
    }
}

struct Spi<'a> {
    bus: &'a Bus,
    enabled: bool,
    rio: &'a Mapping,
    select: u32,
}

impl spi::Bus for Spi<'_> {
    fn read(&self, reg: spi::Register) -> u32 {
        self.bus.read(reg as usize)
    }

    fn write(&self, reg: spi::Register, value: u32) {
        self.bus.write(reg as usize, value);
    }

    fn time(&self, delta: u64) -> u64 {
        controller::time_us(delta)
    }

    fn wait(&self, mask: u32, remaining: u64) {
        if self.enabled {
            self.bus.wait(
                spi::Register::InterruptMask as usize,
                spi::Register::RawInterrupt as usize,
                mask,
                remaining,
            );
        }
    }

    fn select(&self, on: bool) {
        // SAFETY: Chip selects are active low on GPIO8 and GPIO7. The
        // mapped Bank 0 RIO set and clear aliases affect only this bit.
        unsafe {
            self.rio
                .write_shared_device32(if on { 0x3000 } else { 0x2000 }, self.select)
        }
    }
}

// SAFETY: dispatch holds the service lock, checks the active I²C bus
// and lends a validated request and a separate zeroed reply.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_i2c(
    bus: &Bus,
    enabled: u32,
    clock: u32,
    rate: u32,
    request: &Request,
    reply: &mut Reply,
) -> i32 {
    let wire = Wire {
        bus,
        enabled: enabled & (1 << I2C_VECTOR) != 0,
    };
    let r = &request.header;
    let Some(tx) = request.bytes.get(..r.write_count as usize) else {
        return IO_ERROR;
    };
    let Some(rx) = reply.bytes.get_mut(..r.read_count as usize) else {
        return IO_ERROR;
    };
    let result = i2c::transfer(&wire, clock, rate, r.target, tx, rx);
    match result.status {
        i2c::Result::NoDevice => NO_DEVICE,
        i2c::Result::Failed => IO_ERROR,
        i2c::Result::Success => {
            reply.count = result.count;
            reply.hz = result.hz;
            0
        }
    }
}

// SAFETY: dispatch holds the service lock, verifies the firmware mode,
// and lends both windows, a validated request and a disjoint zeroed reply.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_spi(
    bus: &Bus,
    enabled: u32,
    rio: &Mapping,
    clock: u32,
    maximum: u32,
    request: &Request,
    reply: &mut Reply,
) -> i32 {
    let r = &request.header;
    if r.target > 1 || r.write_count == 0 {
        return IO_ERROR;
    }
    let ssi = Spi {
        bus,
        enabled: enabled & (1 << SPI_VECTOR) != 0,
        rio,
        select: 1 << (8 - r.target),
    };
    let rates = spi::Rates {
        source: clock,
        requested: r.hz,
        maximum,
    };
    let Some(tx) = request.bytes.get(..r.write_count as usize) else {
        return IO_ERROR;
    };
    let Some(rx) = reply.bytes.get_mut(..r.write_count as usize) else {
        return IO_ERROR;
    };
    let result = spi::exchange(&ssi, rates, r.mode, r.target, tx, rx);
    match result.status {
        spi::StatusCode::BadArgument => BAD_ARGUMENT,
        spi::StatusCode::Failed => IO_ERROR,
        spi::StatusCode::Success => {
            reply.hz = result.hz;
            reply.count = result.count;
            0
        }
    }
}
