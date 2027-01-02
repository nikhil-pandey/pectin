// SPDX-License-Identifier: MIT
//! BCM2712 register windows from drivers/display/hdmi_kms_bcm2712.cpp at
//! b9ab399f. Retains Cam396's Project Malum credit for the HDMI settings.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
//! The HDMI lock protects all mapping records in the native aperture table.
//! Borrow a record only for the current access, after preflight maps the bank.

use super::{Apertures, Device, ModeSetResult, Timing, Window};
use crate::link::apertures::Mapper;
use crate::link::pipeline::Region;
use crate::link::{completion, phy};
use pectin_kernel_iokit::Mapping;

impl Window {
    fn mapping(&self) -> &Mapping {
        // SAFETY: Each window points to a distinct boot-owned record. The
        // HDMI lock excludes mapping changes throughout this borrow.
        unsafe { &*self.region }
    }
}

impl Mapper for Apertures {
    type Window = Window;

    fn shared(&self) -> &[Window; 3] {
        &self.shared
    }

    fn ports(&self) -> &[[Window; 7]; 2] {
        &self.ports
    }

    fn valid(&self, window: &Window) -> bool {
        window.mapping().valid()
    }

    fn map(&self, window: &Window) -> bool {
        // SAFETY: Under the HDMI lock, preflight is the sole writer and
        // the preceding validity check no longer borrows this record.
        let mapping = unsafe { &mut *window.region };
        mapping.map(window.base, window.bytes as usize, |start, length| {
            // SAFETY: The native board table supplies the register interval.
            // Mapping::map checked its 16 KiB page range before this call.
            unsafe { (self.map_pages)(start, length) }
        })
    }

    fn chip_id(&self) -> u32 {
        // SAFETY: The caller just validated HVS before reading register zero.
        unsafe { self.shared[0].mapping().read32(0) }
    }
}

pub(super) struct Phy<'a> {
    device: &'a Device,
    local: &'a [Window; 7],
}

impl<'a> Phy<'a> {
    // Select addresses only. The lock or a subsequent mapping may fail.
    pub(super) fn new(device: &'a Device, port: u32) -> Option<Self> {
        Some(Self {
            device,
            local: device.apertures.ports.get(port as usize)?,
        })
    }
}

struct Bank<'a, const BYTES: u32, const SHARED: bool = false>(&'a Window);

impl<const BYTES: u32, const SHARED: bool> Region for Bank<'_, BYTES, SHARED> {
    const BYTES: u32 = BYTES;

    fn valid(&self) -> bool {
        self.0.mapping().valid()
    }

    fn read(&self, offset: u32) -> Option<u32> {
        if !offset.is_multiple_of(4) || offset >= BYTES || !self.valid() {
            return None;
        }
        // SAFETY: The native table verifies each bank covers BYTES whole
        // bytes in multiples of four. The live register is word aligned.
        Some(unsafe { self.0.mapping().read32(offset as usize) })
    }

    fn write(&self, offset: u32, value: u32) {
        if offset.is_multiple_of(4) && offset < BYTES {
            let mapping = self.0.mapping();
            if SHARED {
                // SAFETY: The cursor can independently access HVS. These
                // aligned words are live device registers outside Rust RAM.
                unsafe { mapping.write_shared_device32(offset as usize, value) }
            } else {
                // SAFETY: Preflight mapped the bank. The HDMI lock excludes
                // other users of these aligned transmitter registers.
                unsafe { mapping.write32(offset as usize, value) }
            }
        }
    }
}

impl phy::Bus for Phy<'_> {
    fn write_phy(&self, offset: u32, value: u32) {
        Bank::<0x300>(&self.local[3]).write(offset, value)
    }

    fn write_rate(&self, offset: u32, value: u32) {
        Bank::<0x80>(&self.local[4]).write(offset, value)
    }

    fn read_phy(&self, offset: u32) -> Option<u32> {
        Bank::<0x300>(&self.local[3]).read(offset)
    }

    fn delay_us(&self, us: u32) {
        (self.device.ddc.delay)(us)
    }

    fn sleep_ms(&self, ms: u32) {
        (self.device.ddc.sleep)(ms)
    }
}

impl completion::Bus for Phy<'_> {
    fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool {
        self.device.ddc.scdc_write(port, offset, value)
    }

    fn hdmi(&self) -> impl Region {
        Bank::<0x300>(&self.local[1])
    }

    fn dvp(&self) -> impl Region {
        Bank::<0x200>(&self.local[2])
    }

    fn valve(&self) -> impl Region {
        Bank::<0x100>(&self.local[0])
    }

    fn csc(&self) -> impl Region {
        Bank::<0x80>(&self.local[6])
    }

    fn video(&self) -> impl Region {
        Bank::<0x100>(&self.device.apertures.shared[1])
    }

    fn hvs(&self) -> impl Region {
        Bank::<0x1a000, true>(&self.device.apertures.shared[0])
    }

    fn controller(&self) -> impl Region {
        Bank::<0x10>(&self.device.apertures.shared[2])
    }

    fn dsb_sy(&self) {
        #[cfg(target_arch = "aarch64")]
        // SAFETY: Match the explicit pipeline barrier on ARM64. Keep memory
        // effects visible to the compiler on both sides of the instruction.
        unsafe {
            core::arch::asm!("dsb sy", options(nostack, preserves_flags))
        }
    }

    fn packet(&self) -> impl Region {
        Bank::<0x200>(&self.local[5])
    }

    fn separate_packet_bank(&self) -> bool {
        self.local[1].region != self.local[5].region
    }

    fn unconfirmed_hdr(&self, port: u32) {
        (self.device.unconfirmed_hdr)(port)
    }

    fn report(
        &self,
        port: u32,
        timing: &Timing,
        chip: u8,
        out: &ModeSetResult,
        high: bool,
        acknowledged: bool,
    ) {
        // SAFETY: The native logger reads these initialized snapshots
        // synchronously and retains neither pointer.
        unsafe { (self.device.report)(port, timing, chip, out, high, acknowledged) }
    }
}
