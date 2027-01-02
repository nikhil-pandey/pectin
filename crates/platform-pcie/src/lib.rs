//! BCM2712 inbound windows from platform/bcm2712/pcie.hpp at fa7c578.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub trait Registers {
    fn read(&self, offset: u32) -> u32;
    fn write(&self, offset: u32, value: u32);
}

const DMA_BASE: u64 = 1 << 36;

/// Both PCIe root complexes expose the same BAR4 alias for physical memory.
pub const fn dma(physical: u64) -> u64 {
    DMA_BASE | physical
}

/// The PCIe1 max-link-speed property is one big-endian cell. BCM2712
/// accepts Gen 1 through Gen 3 and defaults to Gen 2.
pub fn link_speed(cell: Option<&[u8]>) -> u32 {
    cell.and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .filter(|speed| (1..=3).contains(speed))
        .unwrap_or(2)
}

pub struct Window {
    pub bar: u32,
    pub bus: u64,
    pub host: u64,
}

impl Window {
    pub const fn config(&self) -> u32 {
        if self.bar == 2 {
            0x4034
        } else {
            0x40d4 + 8 * (self.bar - 4)
        }
    }

    pub const fn remap(&self) -> u32 {
        if self.bar == 2 {
            0x40b4
        } else {
            0x410c + 8 * (self.bar - 4)
        }
    }

    fn program(self, io: &impl Registers, log2_size: u32) {
        io.write(self.config(), self.bus as u32 | (log2_size - 15));
        io.write(self.config() + 4, (self.bus >> 32) as u32);
        // BAR2 has no high remap register. Set the enable bit last.
        if self.bar != 2 {
            io.write(self.remap() + 4, (self.host >> 32) as u32);
        }
        io.write(self.remap(), self.host as u32 | 1);
    }
}

pub fn inbound(io: &impl Registers) {
    let command = io.read(4);
    if command & 6 != 6 {
        io.write(4, command | 6);
    }
    // Share SCB0 with firmware, preserving larger apertures.
    let control = io.read(0x4008) | (1 << 12);
    let minimum = 19 << 27;
    let aperture = if control < minimum {
        (control & 0x07ff_ffff) | minimum
    } else {
        control
    };
    io.write(0x4008, aperture);

    Window {
        bar: 2,
        bus: 0,
        host: 0,
    }
    .program(io, 31);
    Window {
        bar: 4,
        bus: DMA_BASE,
        host: 0,
    }
    .program(io, 36);
    Window {
        bar: 5,
        bus: 0x1_0000_0000,
        host: 0x1_0000_0000,
    }
    .program(io, 32);
    Window {
        bar: 6,
        bus: 0xc000_0000,
        host: 0xc000_0000,
    }
    .program(io, 30);
}
