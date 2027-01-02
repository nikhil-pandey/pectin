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

const BANK_SIZE: usize = 0x1000;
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

pub fn acknowledge(bridge: &impl Registers, line: u32) {
    bridge.write(SET + config(line), 1 << 2);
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

// Only setup and routing borrow this under the PCIe configuration lock.
#[repr(C)]
pub struct State {
    active: u64,
    window: u64,
    count: u32,
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<State>() == 24 && align_of::<State>() == 8);
    assert!(offset_of!(State, active) == 0 && offset_of!(State, window) == 8);
    assert!(offset_of!(State, count) == 16);
};

#[repr(C)]
pub struct Banks<R> {
    pub table: R,
    pub bridge: R,
    pub mip: R,
}

pub struct Setup {
    pub host_base: u64,
    pub base: u64,
    pub last_source: u32,
    pub page_mask: u64,
}

impl Setup {
    fn initialize<R: Registers>(
        &self,
        host: &R,
        banks: &Banks<R>,
        mut map: impl FnMut(&R, &IoPages, usize) -> bool,
    ) -> Option<u32> {
        let mut map_region = |region, address, size| {
            map(
                region,
                &IoPages::covering(address, size, self.page_mask),
                size,
            )
        };
        if !map_region(host, self.host_base, 0x10000) {
            return None;
        }
        let endpoint = Access::for_msi(host)?;
        let (cap, entries) = endpoint.msix(self.last_source, VECTOR_COUNT)?;
        let table = self.base.wrapping_add(u64::from(TABLE_OFFSET));
        let bridge = self.base.wrapping_add(0x108000);
        // Keep earlier mappings if a later bank fails. The mapper
        // rejects an empty range only when it reaches that bank.
        if !map_region(&banks.table, table, BANK_SIZE)
            || !map_region(&banks.bridge, bridge, BANK_SIZE)
            || !map_region(&banks.mip, MIP_BASE, MIP_SIZE as usize)
        {
            return None;
        }
        for line in 0..entries {
            if banks.bridge.read(config(line)) & ENABLE != 0 {
                return None;
            }
        }
        if !map_message_window(host, MIP_BASE) {
            return None;
        }
        for line in 0..entries {
            banks.table.write(control(line), MASKED);
        }
        if banks.table.read(control(0)) & MASKED == 0 || !endpoint.enable_msix(cap) {
            return None;
        }
        Some(entries)
    }
}

impl State {
    pub const EMPTY: Self = Self {
        active: 0,
        window: 0,
        count: 0,
    };

    pub fn prepare<R: Registers>(
        &mut self,
        host: &R,
        banks: &Banks<R>,
        setup: Setup,
        map: impl FnMut(&R, &IoPages, usize) -> bool,
    ) -> bool {
        if self.count != 0 {
            return self.window == setup.base;
        }
        let Some(entries) = setup.initialize(host, banks, map) else {
            return false;
        };
        // The endpoint selectors have been restored before publishing the window.
        self.window = setup.base;
        self.count = entries;
        true
    }

    pub fn route<R: Registers>(
        &mut self,
        banks: &Banks<R>,
        line: u32,
        vector: u32,
        level: bool,
        lines: u32,
        mut relay: impl FnMut(u32, bool) -> bool,
    ) -> bool {
        if line >= self.count || vector >= VECTOR_COUNT || self.active & (1 << vector) != 0 {
            return false;
        }
        if !relay(vector, true) {
            return false;
        }
        // Only the first line is checked before enabling the relay. If any
        // ring fails, disable the relay and leave the vector unclaimed.
        let route = Route {
            entries: self.count,
            line,
            vector,
            level,
            lines,
        };
        if !route.program(&banks.table, &banks.bridge, &banks.mip) {
            relay(vector, false);
            return false;
        }
        self.active |= 1 << vector;
        true
    }
}

struct Route {
    entries: u32,
    line: u32,
    vector: u32,
    lines: u32,
    level: bool,
}

impl Route {
    fn program(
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
