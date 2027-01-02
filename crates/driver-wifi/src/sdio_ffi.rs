//! Kernel boundary for the SDIO2 boot probe and station from sdio_bcm2712.cpp at 6a2d43a1.
#![allow(
    unsafe_code,
    reason = "XNU time, IOKit device and DMA mappings and C++ radio ownership"
)]

use crate::sdio::{self, Command, Core, Cores};
use crate::sdio_host::{Bank, Bus, Event, Host, Payload};
use core::mem::{MaybeUninit, offset_of};
use core::slice;
use pectin_kernel_iokit::{Mapping, Operations, UncachedDmaRegion, delay_us, log_words};

// SAFETY: 26B131 imports declared by kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_ml_io_map(address: u64, length: u64) -> usize;
    fn kpi_IOSleep(ms: u32);
    fn kpi_clock_get_uptime(time: &mut u64);
    fn kpi_absolutetime_to_nanoseconds(time: u64, ns: &mut u64);
}

// The owner keeps the controller mapping separate so the DAT1 handler
// never borrows the worker's command state. Neither record moves after init.
#[repr(C)]
pub(crate) struct Kernel {
    controller: *mut Mapping,
    pins: Mapping,
    gpio: Mapping,
    buffer: UncachedDmaRegion,
    descriptor: UncachedDmaRegion,
    ops: *const Operations,
}

type Radio = Host<Kernel>;
const _: () = {
    assert!(size_of::<Radio>() == 176 && align_of::<Radio>() == 8);
    assert!(size_of::<Core>() == 12 && align_of::<Core>() == 4);
    assert!(
        offset_of!(Core, registers) == 0
            && offset_of!(Core, wrapper) == 4
            && offset_of!(Core, revision) == 8
    );
    assert!(size_of::<Cores>() == 52 && align_of::<Cores>() == 4);
    assert!(offset_of!(Cores, arm_cr4) == 0 && offset_of!(Cores, sdio) == 12);
    assert!(offset_of!(Cores, d11) == 24 && offset_of!(Cores, d11_count) == 48);
};

impl Kernel {
    fn window(&self, bank: Bank, offset: u32, width: usize) -> Option<&Mapping> {
        let offset = offset as usize;
        if !offset.is_multiple_of(width) || offset > bank.range().1 - width {
            return None;
        }
        let mapping = match bank {
            // SAFETY: Initialization lends the owner's separate, stationary
            // register mapping. After setup it is immutable through shutdown.
            Bank::Controller => unsafe { self.controller.as_ref()? },
            Bank::Pins => &self.pins,
            Bank::Gpio => &self.gpio,
        };
        mapping.valid().then_some(mapping)
    }
}

impl Bus for Kernel {
    fn map(&mut self, bank: Bank) -> bool {
        let (address, bytes) = bank.range();
        let mapping = match bank {
            // SAFETY: The owner lends the mapping exclusively until
            // initialization completes, before DAT1 can be registered.
            Bank::Controller => unsafe { &mut *self.controller },
            Bank::Pins => &mut self.pins,
            Bank::Gpio => &mut self.gpio,
        };
        mapping.map(address, bytes, |base, size| {
            // SAFETY: These fixed SDIO2, pin and GPIO windows are device memory.
            unsafe { kpi_ml_io_map(base, size) }
        })
    }

    fn read32(&self, bank: Bank, offset: u32) -> u32 {
        let Some(mapping) = self.window(bank, offset, 4) else {
            return 0;
        };
        // SAFETY: The selected register is live and word aligned.
        unsafe { mapping.read32(offset as usize) }
    }

    fn write32(&mut self, bank: Bank, offset: u32, value: u32) {
        if let Some(mapping) = self.window(bank, offset, 4) {
            // SAFETY: Window checks the aligned device range. DAT1 can
            // independently mask the card interrupt during a transfer.
            unsafe { mapping.write_shared_device32(offset as usize, value) }
        }
    }

    fn read16(&self, offset: u32) -> u16 {
        let Some(mapping) = self.window(Bank::Controller, offset, 2) else {
            return 0;
        };
        // SAFETY: The two SDHCI control registers are aligned halfwords.
        unsafe { mapping.read16(offset as usize) }
    }

    fn write16(&mut self, offset: u32, value: u16) {
        if let Some(mapping) = self.window(Bank::Controller, offset, 2) {
            // SAFETY: The worker owns both halfword control registers.
            unsafe { mapping.write16(offset as usize, value) }
        }
    }

    fn now(&self) -> u64 {
        let mut absolute = 0;
        let mut ns = 0;
        // SAFETY: Both KPIs synchronously initialize the supplied local word.
        unsafe {
            kpi_clock_get_uptime(&mut absolute);
            kpi_absolutetime_to_nanoseconds(absolute, &mut ns);
        }
        ns / 1000
    }

    fn sleep_ms(&mut self, ms: u32) {
        // SAFETY: Only the worker thread negotiates with the card.
        unsafe { kpi_IOSleep(ms) }
    }

    fn delay_us(&mut self, us: u32) {
        delay_us(us)
    }

    fn allocate_dma(&mut self) -> bool {
        // SAFETY: No transfer is active during negotiation. The static
        // operations table owns these empty or idle regions until shutdown.
        unsafe {
            let ops = &*self.ops;
            ops.allocate_uncached(&mut self.buffer, 65536, 4096)
                && ops.allocate_uncached(&mut self.descriptor, 4096, 4096)
        }
    }

    fn release_dma(&mut self) {
        // SAFETY: Shutdown stopped the controller. An owner destroyed
        // before initialize has neither operations nor descriptors.
        unsafe {
            if let Some(ops) = self.ops.as_ref() {
                ops.release_uncached(&mut self.buffer);
                ops.release_uncached(&mut self.descriptor);
            }
        }
    }

    fn prepare_dma(&mut self, size: usize, source: Option<&[u8]>) -> Option<u64> {
        if size > self.buffer.size || self.descriptor.size < 12 {
            return None;
        }
        if let Some(bytes) = source {
            if bytes.len() != size {
                return None;
            }
            // SAFETY: The idle, non-cacheable DMA allocation covers the
            // transfer. Complete all writes before publishing the descriptor.
            unsafe {
                let dst = self.buffer.address as *mut u8;
                for (i, byte) in bytes.iter().enumerate() {
                    dst.add(i).write_volatile(*byte);
                }
                core::arch::asm!("dsb st", options(nostack, preserves_flags));
            }
        }
        // SAFETY: This 4 KiB aligned descriptor belongs to the worker
        // until the CMD53 doorbell. A zero 16-bit length encodes 65536.
        unsafe {
            let descriptor = self.descriptor.address as *mut u32;
            descriptor.write_volatile(((size as u32 & 0xffff) << 16) | 0x23);
            descriptor
                .add(1)
                .write_volatile(self.buffer.physical as u32);
            descriptor
                .add(2)
                .write_volatile((self.buffer.physical >> 32) as u32);
            core::arch::asm!("dsb st", options(nostack, preserves_flags));
        }
        Some(self.descriptor.physical)
    }

    fn finish_read(&self, out: &mut [MaybeUninit<u8>]) {
        if out.len() > self.buffer.size {
            return;
        }
        // SAFETY: Only called after TRANSFER_DONE. Order CPU reads after
        // device completion and stay within the same prepared allocation.
        unsafe {
            core::arch::asm!("dsb ld", options(nostack, preserves_flags));
            let src = self.buffer.address as *const u8;
            for (i, byte) in out.iter_mut().enumerate() {
                byte.write(src.add(i).read_volatile());
            }
        }
    }

    fn log(&self, event: Event) {
        use Event::*;
        // SAFETY: Each format has one word per conversion. Both string
        // arguments point to static C strings throughout the synchronous log.
        unsafe {
            match event {
                Cleanup => log_words(c"[pectin:wifi] SDHCI reset failed during cleanup\n", &[]),
                Inhibited(index, state) => log_words(c"[pectin:wifi] CMD%u inhibited (PSTATE=%08x)\n", &[index as u64, state as u64]),
                Failed(index, argument, status) => log_words(
                    c"[pectin:wifi] CMD%u failed (ARG=%08x INT=%08x)\n",
                    &[index as u64, argument as u64, status as u64],
                ),
                Rejected(index, argument, response) => log_words(
                    c"[pectin:wifi] CMD%u rejected (ARG=%08x R5=%08x)\n",
                    &[index as u64, argument as u64, response as u64],
                ),
                DmaTimeout(size, status) => log_words(
                    c"[pectin:wifi] CMD53 ADMA2 timeout/error (size=%zu INT=%08x)\n",
                    &[size as u64, status as u64],
                ),
                BufferTimeout(block, status) => log_words(
                    c"[pectin:wifi] CMD53 buffer timeout/error (block=%u INT=%08x)\n",
                    &[block as u64, status as u64],
                ),
                CompletionTimeout(status) => log_words(c"[pectin:wifi] CMD53 completion timeout/error (INT=%08x)\n", &[status as u64]),
                InvalidCis(function, address) => log_words(
                    c"[pectin:wifi] malformed/unreadable F%u CIS (address=%05x)\n",
                    &[function as u64, address as u64],
                ),
                EnableTimeout(function, ready) => log_words(
                    c"[pectin:wifi] F%u enable timed out (IORx=%02x)\n",
                    &[function as u64, ready as u64],
                ),
                MappingFailed => log_words(c"[pectin:wifi] SDIO2 MMIO map failed\n", &[]),
                ResetFailed => log_words(c"[pectin:wifi] SDIO2 reset timed out\n", &[]),
                Power(d0) => log_words(
                    c"[pectin:wifi] SDIO2 %s WL_ON asserted (150 ms)\n",
                    &[(if d0 { c"D0" } else { c"C0" }).as_ptr() as u64],
                ),
                IdentificationClock(base) => {
                    log_words(c"[pectin:wifi] SDIO2 identification clock unstable (base=%u MHz)\n", &[base as u64])
                }
                UnexpectedOcr(response) => log_words(c"[pectin:wifi] unexpected initial SDIO OCR=%08x\n", &[response as u64]),
                Initial(response, functions, voltage) => log_words(
                    c"[pectin:wifi] CMD5 initial R4=%08x (functions=%u voltage=%08x)\n",
                    &[response as u64, functions as u64, voltage as u64],
                ),
                OcrTimeout(response) => log_words(c"[pectin:wifi] CMD5 OCR busy timeout (R4=%08x)\n", &[response as u64]),
                SwitchFailed(state) => log_words(
                    c"[pectin:wifi] SDIO2 1.8 V switch failed (PSTATE=%08x), staying at high speed\n",
                    &[state as u64],
                ),
                Ready(ocr, rca) => log_words(c"[pectin:wifi] CMD5 ready (OCR=%08x RCA=%04x)\n", &[ocr as u64, rca as u64]),
                MissingSpeed(speed, capability) => log_words(
                    c"[pectin:wifi] SDIO2 high-speed capability unavailable (CCCR SPEED=%02x CAP=%08x)\n",
                    &[speed as u64, capability as u64],
                ),
                ClockFailed => log_words(c"[pectin:wifi] SDIO2 high-speed clock unstable\n", &[]),
                Speed(ddr, revision, uhs, switched) => log_words(
                    c"[pectin:wifi] SDIO2 four-bit %s (target=50 MHz CCCR=%02x UHS=%02x 1.8 V switch=%u)\n",
                    &[
                        (if ddr { c"DDR50" } else { c"high speed" }).as_ptr() as u64,
                        revision as u64,
                        uhs as u64,
                        switched as u64,
                    ],
                ),
                Identity(function, vendor, device, block_size) => log_words(
                    c"[pectin:wifi] F%u CIS (MANFID=%04x:%04x max_block=%u)\n",
                    &[function as u64, vendor as u64, device as u64, block_size as u64],
                ),
                UnexpectedIdentity => log_words(c"[pectin:wifi] unexpected CYW43455 CIS identity or block sizes\n", &[]),
                Configured(true) => log_words(
                    c"[pectin:wifi] F1 ready; F2 block size configured (64-bit ADMA2 DMA enabled)\n",
                    &[],
                ),
                Configured(false) => log_words(c"[pectin:wifi] F1 ready; F2 block size configured (PIO)\n", &[]),
            }
        }
    }
}

// SAFETY: The native radio owns a zero-filled, 8-byte-aligned 176-byte slot.
// Every field admits all-zero bits, including the empty DMA descriptor options.
// The mapping and static IOKit operations remain live until the radio is destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_init(
    host: &mut Radio,
    controller: *mut Mapping,
    ops: *const Operations,
    d0: bool,
) -> bool {
    host.bus.controller = controller;
    host.bus.ops = ops;
    host.initialize(d0).is_some()
}

// SAFETY: Destruction follows DAT1 unregistration and exclusive worker shutdown.
// A radio destroyed before initialize owns only the empty, zero-filled slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_release(host: &mut Radio) {
    host.shutdown();
}

// SAFETY: The worker pauses DAT1 while power cycling its initialized host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_restart(host: &mut Radio) -> bool {
    host.restart().is_some()
}

// SAFETY: The firmware worker lends its initialized host exclusively.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_probe(host: &mut Radio) {
    host.begin_probe();
}

// SAFETY: The firmware worker reads the device selected during initialization.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_device(host: &Radio) -> u16 {
    host.device
}

// SAFETY: The worker owns the initialized host and the separate output byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_read(
    host: &mut Radio,
    function: u32,
    address: u32,
    out: &mut MaybeUninit<u8>,
) -> bool {
    let Some(value) = host.read(function, address) else {
        return false;
    };
    out.write(value);
    true
}

// SAFETY: Only the worker issues commands on this initialized host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_write(
    host: &mut Radio,
    function: u32,
    address: u32,
    value: u8,
) -> bool {
    host.write(function, address, value).is_some()
}

// SAFETY: The single command worker owns the initialized host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_enable(host: &mut Radio, function: u32) -> bool {
    host.enable(function).is_some()
}

// SAFETY: Backplane supplies a separate size-byte allocation, readable and
// initialized for writes, exclusively writable for reads. It cannot overlap
// the worker-owned host, device memory or the private ADMA2 bounce buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_transfer(
    host: &mut Radio,
    write: bool,
    function: u32,
    address: u32,
    increment: bool,
    blocks_mode: bool,
    block_size: u32,
    data: *mut u8,
    size: usize,
) -> bool {
    if data.is_null() || size == 0 || size > isize::MAX as usize {
        return false;
    }
    let command = Command {
        write,
        function,
        address,
        increment,
        blocks_mode,
    };
    let bytes = if write {
        // SAFETY: Native write sources remain initialized for this call.
        Payload::Write(unsafe { slice::from_raw_parts(data, size) })
    } else {
        // SAFETY: A failed read can leave a partially initialized destination.
        Payload::Read(unsafe { slice::from_raw_parts_mut(data.cast(), size) })
    };
    host.transfer(command, block_size, bytes).is_some()
}

// SAFETY: Backplane lends its initialized cache and output independently
// of the worker's SDIO state. Discovery keeps partial results private.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_host_cores(
    host: &mut Radio,
    window: &mut u32,
    erom: u32,
    out: &mut Cores,
) -> bool {
    sdio::cores(out, window, erom, host, Radio::direct, |host, plan| {
        let mut bytes = [MaybeUninit::new(0); 4];
        host.execute(plan, Payload::Read(&mut bytes))?;
        // SAFETY: All four bytes start initialized. The aligned PIO word
        // read replaces them with the result of the completed transfer.
        Some(unsafe { bytes.map(|byte| byte.assume_init()) })
    })
    .is_some()
}

const CARD_INTERRUPT: u32 = 1 << 8;

// SAFETY: DAT1 holds its own registration and controller mapping loan.
// It never borrows the command worker or changes the underlying mapping.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_enabled(mapping: &Mapping, enabled: bool) {
    // SAFETY: Registered DAT1 owns the card bit only. Drop the GIC
    // signal before disabling detection. Leave command/error status intact.
    unsafe {
        if !enabled {
            mapping.write_shared_device32(0x38, 0);
        }
        let mask = mapping.read32(0x34) & !CARD_INTERRUPT;
        mapping.write_shared_device32(0x34, if enabled { mask | CARD_INTERRUPT } else { mask });
        if enabled {
            mapping.write_shared_device32(0x38, CARD_INTERRUPT);
        }
    }
}

// SAFETY: The interrupt filter lends the stable 0x600-byte SDIO2 mapping.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_asserted(mapping: &Mapping) -> bool {
    // SAFETY: Aligned status word in the registered device window.
    unsafe { mapping.read32(0x30) & CARD_INTERRUPT != 0 }
}
