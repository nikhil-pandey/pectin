//! RP1 configuration cycles from platform/bcm2712/rp1_endpoint.hpp at fa7c578.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use crate::pcie::Registers;

const BUS_NUMBERS: u32 = 0x18;
const DEFAULT_BUSES: u32 = 0x10100;
const INDEX: u32 = 0x9000;
const DATA: u32 = 0x8000;
const PCI_LO: u32 = 0x400c;
const PCI_HI: u32 = 0x4010;
const BASE_LIMIT: u32 = 0x4070;
const BAR_ADDRESS: u32 = !15;
const MSIX_ENABLED: u32 = 1 << 31;

pub const TABLE_OFFSET: u32 = 0x410000;
pub const PCIE2_BASE: u64 = 0x10_0012_0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Endpoint {
    pub(crate) base: u64,
    pub(crate) id: u32,
    pub(crate) class_revision: u32,
    pub(crate) subsystem: u32,
    pub(crate) link: u16,
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<Endpoint>() == 24 && align_of::<Endpoint>() == 8);
    assert!(offset_of!(Endpoint, base) == 0 && offset_of!(Endpoint, id) == 8);
    assert!(offset_of!(Endpoint, class_revision) == 12 && offset_of!(Endpoint, subsystem) == 16);
    assert!(offset_of!(Endpoint, link) == 20);
};

// The caller holds the configuration lock. Restore both selectors on every
// return path, including when firmware left the secondary bus unnumbered.
pub struct Access<'a, R: Registers> {
    host: &'a R,
    buses: u32,
    index: u32,
}

impl<'a, R: Registers> Access<'a, R> {
    fn select(host: &'a R) -> Self {
        let buses = host.read(BUS_NUMBERS);
        let index = host.read(INDEX);
        let bus = if buses == 0 {
            host.write(BUS_NUMBERS, DEFAULT_BUSES);
            1
        } else {
            (buses >> 8) & 255
        };
        host.write(INDEX, bus << 20);
        Self { host, buses, index }
    }

    fn read(&self, offset: u32) -> u32 {
        self.host.read(DATA + offset)
    }

    fn ready(&self) -> bool {
        self.read(0) == 0x0001_1de4 && self.read(4) & 6 == 6
    }

    fn capability(&self) -> Option<u32> {
        if !self.ready() || self.read(4) & (1 << 20) == 0 {
            return None;
        }
        let mut offset = self.read(0x34) & 0xfc;
        for _ in 0..48 {
            if offset < 64 {
                break;
            }
            let cap = self.read(offset);
            if cap & 255 == 0x11 {
                return Some(offset);
            }
            offset = (cap >> 8) & 0xfc;
        }
        None
    }

    pub fn for_msi(host: &'a R) -> Option<Self> {
        if host.read(0x4068) & 0x30 != 0x30 || !matches!(host.read(BUS_NUMBERS), 0 | DEFAULT_BUSES)
        {
            return None;
        }
        Some(Self::select(host))
    }

    pub fn msix(&self, last_source: u32, vectors: u32) -> Option<(u32, u32)> {
        let cap = self.capability()?;
        let control = self.read(cap);
        if control & (MSIX_ENABLED | (1 << 30)) != 0 || self.read(cap + 4) != 0 {
            return None;
        }
        let entries = ((control >> 16) & 0x7ff) + 1;
        let bar0 = self.read(0x10) & BAR_ADDRESS;
        let bar1 = self.read(0x14) & BAR_ADDRESS;
        if entries <= last_source
            || entries > vectors
            || bar1 != self.host.read(PCI_LO)
            || self.host.read(PCI_HI) != 0
            || bar0.wrapping_sub(bar1) != TABLE_OFFSET
            || (self.host.read(BASE_LIMIT) >> 20) < (TABLE_OFFSET >> 20)
        {
            return None;
        }
        Some((cap, entries))
    }

    pub fn enable_msix(&self, cap: u32) -> bool {
        self.host.write(DATA + cap, self.read(cap) | MSIX_ENABLED);
        self.read(cap) & MSIX_ENABLED != 0
    }
}

impl<R: Registers> Drop for Access<'_, R> {
    fn drop(&mut self) {
        self.host.write(INDEX, self.index);
        if self.buses == 0 {
            self.host.write(BUS_NUMBERS, 0);
        }
    }
}

pub fn discover(host: &impl Registers) -> Option<Endpoint> {
    if host.read(0x4068) & 0x30 != 0x30 {
        return None;
    }
    let buses = host.read(BUS_NUMBERS);
    let secondary = (buses >> 8) & 255;
    if buses != 0 && (secondary == 0 || secondary > ((buses >> 16) & 255)) {
        return None;
    }
    let device = Access::select(host);
    if !device.ready() {
        return None;
    }

    // WIN0 uses inclusive CPU megabyte limits. Check the entire 4 MiB BAR1.
    let limits = host.read(BASE_LIMIT);
    let first = u64::from(((host.read(0x4080) & 255) << 12) | ((limits >> 4) & 4095));
    let last = u64::from(((host.read(0x4084) & 255) << 12) | (limits >> 20));
    let pci = (u64::from(host.read(PCI_HI)) << 32) | u64::from(host.read(PCI_LO));
    let reg = device.read(0x14);
    let offset = u64::from(reg & BAR_ADDRESS).checked_sub(pci)?;
    if reg & 7 != 0
        || first == 0
        || last < first + 3
        || offset > ((last - first - 3) << 20)
        || offset & 0x3f_ffff != 0
    {
        return None;
    }
    let class_revision = device.read(8);
    if class_revision == u32::MAX {
        return None;
    }
    Some(Endpoint {
        base: (first << 20) + offset,
        id: device.read(0),
        class_revision,
        subsystem: device.read(0x2c),
        link: (host.read(0xbc) >> 16) as u16,
    })
}
