//! Controller, namespace and SMART report fields from drivers/storage/nvme/identify.hpp.
#![forbid(unsafe_code)]

use crate::pages;

// The longest VS register string is "65535.255.255" followed by a NUL.
pub fn revision(version: u32, output: &mut [u8; 16]) {
    let mut bytes = output.iter_mut();
    let mut push = |byte| {
        if let Some(slot) = bytes.next() {
            *slot = byte;
        }
    };
    let parts = [version >> 16, (version >> 8) & 0xff, version & 0xff];
    for (index, mut value) in parts.into_iter().enumerate() {
        if index == 2 && value == 0 {
            break;
        }
        if index != 0 {
            push(b'.');
        }
        let mut digits = [0; 5];
        let mut count = 0;
        for digit in &mut digits {
            *digit = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        for &digit in digits.iter().take(count).rev() {
            push(digit);
        }
    }
    push(0);
}

// The native owner fills in the link and version before Identify. Discovery
// mutates only the report fields and preserves everything else.
#[repr(C)]
pub struct ControllerInfo {
    pub online: bool,
    pub pcie_gen: u8,
    pub pcie_width: u8,
    pub revision_id: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsys_vendor_id: u16,
    pub subsys_id: u16,
    pub link_status: u16,
    pub nvme_version: u32,
    pub sector_bytes: u32,
    pub total_blocks: u64,
    pub max_transfer_bytes: u32,
    pub hmpre_pages: u32,
    pub hmmin_pages: u32,
    pub hmminds_pages: u32,
    pub hmmaxd: u16,
    pub hmb_bytes: u64,
    pub rtd3e_us: u32,
    pub supports_trim: bool,
    pub supports_vwc: bool,
    pub model: [u8; 41],
    pub serial: [u8; 21],
    pub firmware: [u8; 9],
    pub smart: SmartHealth,
}

pub struct Namespace {
    pub total_blocks: u64,
    pub sector_bytes: u32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct SmartHealth {
    pub valid: bool,
    pub critical_warning: u8,
    pub temperature_k: u16,
    pub avail_spare: u8,
    pub avail_spare_thresh: u8,
    pub pct_used: u8,
    pub data_units_read: u64,
    pub data_units_written: u64,
    pub power_cycles: u64,
    pub power_on_hours: u64,
    pub media_errors: u64,
}

// Every read is a single byte, including unaligned fields on uncached mappings.
pub struct Report<R>(pub R);

impl<R: Fn(usize) -> u8> Report<R> {
    pub fn little<const N: usize>(&self, offset: usize) -> [u8; N] {
        core::array::from_fn(|i| (self.0)(offset + i))
    }

    // Keep each text field's extent visible to the DMA bounds check.
    #[inline(always)]
    fn text(&self, offset: usize, output: &mut [u8]) {
        let mut end = output.len().saturating_sub(1);
        while end != 0 && matches!((self.0)(offset + end - 1), 0 | b' ') {
            end -= 1;
        }
        for (i, byte) in output.iter_mut().enumerate() {
            if i == end {
                *byte = 0;
                break;
            }
            let ch = (self.0)(offset + i);
            *byte = if (b' '..=b'~').contains(&ch) {
                ch
            } else {
                b' '
            };
        }
    }

    pub fn snapshot(&self, destination: &mut [u8]) {
        for (offset, byte) in destination.iter_mut().enumerate() {
            *byte = (self.0)(offset);
        }
    }

    // Retain the complete Identify response for SMART clients before reading
    // the selected controller fields from the DMA page a second time.
    pub fn controller(&self, info: &mut ControllerInfo, snapshot: &mut [u8; 4096]) {
        self.snapshot(snapshot);
        self.text(4, &mut info.serial);
        self.text(24, &mut info.model);
        self.text(64, &mut info.firmware);
        info.rtd3e_us = u32::from_le_bytes(self.little(88));
        info.hmpre_pages = u32::from_le_bytes(self.little(272));
        info.hmmin_pages = u32::from_le_bytes(self.little(276));
        info.hmminds_pages = u32::from_le_bytes(self.little(332));
        info.hmmaxd = u16::from_le_bytes(self.little(336));
        info.supports_trim = u16::from_le_bytes(self.little(520)) & 4 != 0;
        info.supports_vwc = (self.0)(525) & 1 != 0;
        info.max_transfer_bytes = pages::transfer_limit((self.0)(77));
    }

    pub fn save_namespace(&self, info: &mut ControllerInfo, snapshot: &mut [u8; 4096]) -> bool {
        let namespace = self.first_namespace();
        // An invalid format still publishes the block count. Leave the
        // previous sector size and namespace snapshot untouched on failure.
        info.total_blocks = namespace.total_blocks;
        if namespace.sector_bytes == 0 {
            return false;
        }
        info.sector_bytes = namespace.sector_bytes;
        self.snapshot(snapshot);
        true
    }

    pub fn first_namespace(&self) -> Namespace {
        let total_blocks = u64::from_le_bytes(self.little(0));
        let format = (self.0)(26) & 15;
        let exponent = (self.0)(130 + 4 * usize::from(format));
        let sector_bytes = if total_blocks != 0 && (9..=16).contains(&exponent) {
            1 << exponent
        } else {
            0
        };
        Namespace {
            total_blocks,
            sector_bytes,
        }
    }

    // Write directly to the driver's summary. Returning a temporary here
    // pulls in a freestanding memcpy using XNU's reserved x18 (P100).
    pub fn health(&self, summary: &mut SmartHealth) {
        summary.valid = true;
        summary.critical_warning = (self.0)(0);
        summary.temperature_k = u16::from_le_bytes(self.little(1));
        summary.avail_spare = (self.0)(3);
        summary.avail_spare_thresh = (self.0)(4);
        summary.pct_used = (self.0)(5);
        // Publish the low 64 bits of the 128-bit counters.
        summary.data_units_read = u64::from_le_bytes(self.little(32));
        summary.data_units_written = u64::from_le_bytes(self.little(48));
        summary.power_cycles = u64::from_le_bytes(self.little(112));
        summary.power_on_hours = u64::from_le_bytes(self.little(128));
        summary.media_errors = u64::from_le_bytes(self.little(160));
    }
}
