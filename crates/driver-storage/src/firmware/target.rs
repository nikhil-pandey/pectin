//! Firmware declarations from rp1_targets.hpp at fa7c578, previously decoded
//! in platform-rp1/src/firmware.rs. Collection follows boot_device.cpp at da19de3.
#![forbid(unsafe_code)]

use crate::boot;
use core::mem::MaybeUninit;

pub type TargetList<'list> = Option<&'list mut Target<'list>>;

/// Retained nodes outlive the tree. Copy the name and keep no property pointers.
#[repr(C)]
pub struct Target<'list> {
    pub next: TargetList<'list>,
    pub compatible: [u8; 64],
    pub hz: u32,
    pub address: u8,
    pub mode: u8,
    pub spi: bool,
}

// The GPIO consumer traverses these nodes using platform-rp1::Target.
// References in the owned list use the null niche for the end marker.
const _: () = {
    use core::mem::offset_of;
    type Node = Target<'static>;
    assert!(size_of::<Node>() == 80 && align_of::<Node>() == 8);
    assert!(offset_of!(Node, next) == 0 && offset_of!(Node, compatible) == 8);
    assert!(offset_of!(Node, hz) == 72 && offset_of!(Node, address) == 76);
    assert!(offset_of!(Node, mode) == 77 && offset_of!(Node, spi) == 78);
};

#[derive(Default)]
pub(super) struct Declaration<'a> {
    compatible: &'a [u8],
    reg: &'a [u8],
    status: Option<&'a [u8]>,
    frequency: &'a [u8],
    phase: bool,
    polarity: bool,
    unsupported: bool,
}

impl<'a> Declaration<'a> {
    pub(super) fn property(&mut self, name: &[u8], value: &'a [u8]) {
        match name {
            b"compatible" => self.compatible = value,
            b"reg" => self.reg = value,
            b"status" => self.status = Some(value),
            b"spi-max-frequency" => self.frequency = value,
            b"spi-cpha" => self.phase = true,
            b"spi-cpol" => self.polarity = true,
            b"spi-cs-high" | b"spi-3wire" | b"spi-lsb-first" => self.unsupported = true,
            _ => {}
        }
    }

    pub(super) fn finish<'list>(
        &self,
        spi: bool,
        targets: &mut TargetList<'list>,
        allocate: impl FnOnce() -> Option<&'list mut MaybeUninit<Target<'list>>>,
    ) {
        let mut compatible = [0; 64];
        let mut hz = 0;
        let mut mode = 0;
        let Some(address) = self.decode(spi, &mut compatible, &mut hz, &mut mode) else {
            return;
        };
        if compatible[0] == 0 {
            return;
        }

        // Keep the disabled node so a third declaration cannot reclaim the address.
        let mut current = targets.as_deref_mut();
        while let Some(previous) = current {
            if previous.address == address && previous.spi == spi {
                previous.compatible[0] = 0;
                previous.hz = 0;
                return;
            }
            current = previous.next.as_deref_mut();
        }
        if let Some(slot) = allocate() {
            let target = slot.write(Target {
                next: targets.take(),
                compatible: [0; 64],
                hz,
                address,
                mode,
                spi,
            });
            // Moving the array by value pulls in the freestanding memcpy that uses x18.
            boot::copy_field(&mut target.compatible, &compatible);
            *targets = Some(target);
        }
    }

    fn decode(
        &self,
        spi: bool,
        compatible: &mut [u8; 64],
        hz: &mut u32,
        mode: &mut u8,
    ) -> Option<u8> {
        if self.unsupported
            || !matches!(self.status, None | Some(b"ok\0" | b"okay\0"))
            || self.compatible.last() != Some(&0)
        {
            return None;
        }
        let address = u32::from_be_bytes(self.reg.try_into().ok()?);
        if spi {
            if address > 1 || self.compatible == b"spidev\0" {
                return None;
            }
            *hz = u32::from_be_bytes(self.frequency.try_into().ok()?);
            if *hz == 0 {
                return None;
            }
            *mode = u8::from(self.phase) | (u8::from(self.polarity) << 1);
        } else if !(8..0x78).contains(&address) {
            return None;
        }
        // Copy the most specific compatible before the firmware tree is released.
        for (index, byte) in self
            .compatible
            .iter()
            .copied()
            .take_while(|&b| b != 0)
            .enumerate()
        {
            if index >= compatible.len() - 1 {
                return None;
            }
            compatible[index] = byte;
        }
        Some(address as u8)
    }
}
