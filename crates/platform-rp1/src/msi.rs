//! PCIe MSI windows and RP1 MSI-X setup from rp1_msi.{hpp,cpp} at fa7c578.
//! NVMe BAR7 reuse follows nvme_bcm2712.cpp at 3f5d1430.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use pectin_kernel_io_pages::IoPages;

use crate::endpoint::{Access, TABLE_OFFSET};
use crate::pcie::{Registers, Window};

pub const MESSAGE_ADDRESS: u64 = 0xff_ffff_f000;
pub const MIP_BASE: u64 = 0x10_0013_0000;
pub const MIP1_BASE: u64 = 0x10_0013_1000;
pub const MIP_SIZE: u32 = 0xc0;
pub const VECTOR_COUNT: u32 = 64;

const BANK_SIZE: u32 = 0x1000;
const MASKED: u32 = 1;
const ENABLE: u32 = 1;
const IACK_ENABLE: u32 = 8;
const SET: u32 = 0x800;
const CLEAR: u32 = 0xc00;

fn control(line: u32) -> u32 {
    16 * line + 12
}

fn config(line: u32) -> u32 {
    8 + 4 * line
}

fn message_window(mip: u64) -> Window {
    Window {
        bar: 7,
        bus: MESSAGE_ADDRESS,
        host: mip,
    }
}

fn map_message_window(host: &impl Registers, mip: u64) -> bool {
    let page = message_window(mip);
    let config = page.config();
    let remap = page.remap();
    // BAR7 uses a special code for the 4 KiB aperture.
    let config_value = page.bus as u32 | 0x1c;
    let remap_value = page.host as u32 | 1;
    if host.read(config) != 0
        || host.read(config + 4) != 0
        || host.read(remap) != 0
        || host.read(remap + 4) != 0
    {
        return false;
    }
    host.write(config + 4, (page.bus >> 32) as u32);
    host.write(config, config_value);
    host.write(remap + 4, (page.host >> 32) as u32);
    host.write(remap, remap_value);
    host.read(config) == config_value
        && host.read(config + 4) == (page.bus >> 32) as u32
        && host.read(remap + 4) == (page.host >> 32) as u32
        && host.read(remap) == remap_value
}

pub fn map_nvme_message_window(host: &impl Registers, mip: u64) -> bool {
    if map_message_window(host, mip) {
        return true;
    }
    if mip != MIP1_BASE {
        return false;
    }
    // PCIe1 can reuse firmware's BAR7. Read the low remap word again for
    // the enable bit only if the first read identifies the MIP1 page.
    let remap = message_window(mip).remap();
    host.read(remap) & !0xfff == MIP1_BASE as u32 && host.read(remap) & 1 != 0
}

pub fn prepare(
    host: &impl Registers,
    table: &impl Registers,
    bridge: &impl Registers,
    base: u64,
    last_source: u32,
    page_mask: u64,
    map: impl FnOnce(&IoPages, &IoPages, &IoPages, u32, u32) -> bool,
) -> Option<u32> {
    let endpoint = Access::for_msi(host)?;
    let (cap, entries) = endpoint.msix(last_source, VECTOR_COUNT)?;
    let bank = |offset| IoPages::covering(base.wrapping_add(offset), BANK_SIZE as usize, page_mask);
    // The native mapper rejects an empty range only when it reaches that bank.
    if !map(
        &bank(u64::from(TABLE_OFFSET)),
        &bank(0x108000),
        &IoPages::covering(MIP_BASE, MIP_SIZE as usize, page_mask),
        BANK_SIZE,
        MIP_SIZE,
    ) {
        return None;
    }
    for line in 0..entries {
        if bridge.read(config(line)) & ENABLE != 0 {
            return None;
        }
    }
    if !map_message_window(host, MIP_BASE) {
        return None;
    }
    for line in 0..entries {
        table.write(control(line), MASKED);
    }
    if table.read(control(0)) & MASKED == 0 || !endpoint.enable_msix(cap) {
        return None;
    }
    Some(entries)
}

// The native caller commits this mask only after the relay and route succeed.
pub fn claim(active: u64, count: u32, line: u32, vector: u32) -> u64 {
    if line >= count || vector >= VECTOR_COUNT || active & (1 << vector) != 0 {
        return 0;
    }
    active | (1 << vector)
}

pub struct Route {
    pub entries: u32,
    pub line: u32,
    pub vector: u32,
    pub lines: u32,
    pub level: bool,
}

impl Route {
    pub fn program(
        &self,
        table: &impl Registers,
        bridge: &impl Registers,
        mip: &impl Registers,
    ) -> bool {
        let Self {
            entries,
            line,
            vector,
            lines,
            level,
        } = *self;
        if lines == 0 || lines > entries || line > entries - lines || vector >= VECTOR_COUNT {
            return false;
        }
        let end = line + lines;
        for i in line..end {
            if table.read(control(i)) & MASKED == 0 || bridge.read(config(i)) & ENABLE != 0 {
                return false;
            }
        }

        let bank = vector / 32 * 0x10;
        let mask = 1 << (vector % 32);
        mip.write(0x60 + bank, mip.read(0x60 + bank) | mask);
        mip.write(0x20 + bank, mip.read(0x20 + bank) | mask);
        mip.write(0x40 + bank, mip.read(0x40 + bank) & !mask);

        // One vector serves every event ring. If any entry stays masked,
        // mask all entries written so far and leave every RP1 source disabled.
        for i in line..end {
            let offset = 16 * i;
            table.write(offset, MESSAGE_ADDRESS as u32);
            table.write(offset + 4, (MESSAGE_ADDRESS >> 32) as u32);
            table.write(offset + 8, vector);
            if !level {
                bridge.write(CLEAR + config(i), IACK_ENABLE);
            }
            table.write(control(i), 0);
            if table.read(control(i)) & MASKED != 0 {
                for j in line..=i {
                    table.write(control(j), MASKED);
                }
                return false;
            }
        }
        let flags = ENABLE | if level { IACK_ENABLE } else { 0 };
        for i in line..end {
            bridge.write(SET + config(i), flags);
        }
        true
    }
}
