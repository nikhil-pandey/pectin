//! Firmware property collection from drivers/storage/boot_device.cpp at 78de17a.
#![forbid(unsafe_code)]

use crate::boot::{self, Selection};
use crate::fdt::{self, Event, Node};
use core::ffi::CStr;
use core::mem::MaybeUninit;
use target::{Declaration, Target, TargetList};

pub mod target;
#[cfg(test)]
mod tests;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct HdmiAudioNode {
    pub compatible: [u8; 20],
    pub dma_parent: u32,
    pub dma_request: u32,
}

impl HdmiAudioNode {
    fn property(&mut self, expected: &[u8], name: &[u8], value: &[u8]) {
        match (name, value) {
            (b"compatible", _) if value.starts_with(expected) => {
                boot::copy_field(&mut self.compatible, expected);
            }
            (b"dmas", &[a, b, c, d, e, f, g, h]) => {
                self.dma_parent = u32::from_be_bytes([a, b, c, d]);
                self.dma_request = u32::from_be_bytes([e, f, g, h]);
            }
            _ => {}
        }
    }
}

/// Caller-owned part of the startup state. No references to the temporary
/// firmware mapping survive the walk.
#[repr(C)]
pub struct Firmware {
    pub boot_mode: u32,
    pub partition: u32,
    pub rsts: u32,
    pub power_reset: u32,
    pub usb_version: u32,
    pub usb_port: u32,
    pub usb_route: u32,
    pub usb_lun: u32,
    pub hdmi: [HdmiAudioNode; 2],
    pub dma40_phandle: u32,
    pub dma40_cells: u32,
    pub dma40_channel_mask: u32,
    pub canonical: [u8; 16],
    pub gpt: [u8; 16],
    pub text: [u8; 37],
    pub eth_mac: [u8; 6],
    pub have_boot_mode: bool,
    pub have_partition: bool,
    pub have_rsts: bool,
    pub have_power_reset: bool,
    pub have_usb: bool,
    pub recorded: bool,
    pub record_malformed: bool,
    pub dma40_compatible: bool,
    pub have_eth_mac: bool,
}

impl Firmware {
    /// Preserve properties seen before a malformed token, just as the
    /// native walker does. The caller separately records a successful walk.
    pub fn collect<'list>(
        &mut self,
        tree: &[u8],
        mut parse: impl FnMut(&[u8; 37], &mut [u8; 16]) -> bool,
        targets: &mut TargetList<'list>,
        mut allocate: impl FnMut() -> Option<&'list mut MaybeUninit<Target<'list>>>,
    ) -> Result<(), &'static CStr> {
        let mut declaration = Declaration::default();
        fdt::walk(tree, |event| match event {
            Event::Property(Node::Target, name, value) => {
                declaration.property(name.to_bytes(), value);
            }
            Event::EndTarget(bus) => {
                // Moving the declaration by value can pull in a memcpy that uses x18.
                declaration.finish(bus == Node::Spi0, targets, &mut allocate);
                declaration = Declaration::default();
            }
            Event::Property(node, name, value) => {
                self.property(node, name.to_bytes(), value, &mut parse);
            }
        })
    }

    fn property(
        &mut self,
        node: Node,
        name: &[u8],
        value: &[u8],
        parse: impl FnMut(&[u8; 37], &mut [u8; 16]) -> bool,
    ) {
        const DMA40: &[u8] = b"brcm,bcm2712-dma\0";
        match (node, name) {
            (Node::Chosen, b"bootargs") => {
                let selection = boot::bootargs(
                    value,
                    &mut self.canonical,
                    &mut self.gpt,
                    &mut self.text,
                    parse,
                );
                if selection != Selection::Absent {
                    self.recorded = selection == Selection::Recorded;
                    self.record_malformed = selection == Selection::Malformed;
                }
            }
            (Node::Hdmi0, _) => self.hdmi[0].property(b"brcm,bcm2712-hdmi0\0", name, value),
            (Node::Hdmi1, _) => self.hdmi[1].property(b"brcm,bcm2712-hdmi1\0", name, value),
            (Node::Dma40, b"compatible") if value.len() >= DMA40.len() => {
                self.dma40_compatible = value.starts_with(DMA40);
            }
            (Node::Eth, b"local-mac-address" | b"mac-address") => {
                if let Ok(mac) = <[u8; 6]>::try_from(value)
                    && mac[0] & 1 == 0
                    && mac != [0; 6]
                {
                    self.eth_mac = mac;
                    self.have_eth_mac = true;
                }
            }
            _ => {
                if let Ok(cell) = value.try_into() {
                    self.cell(node, name, u32::from_be_bytes(cell));
                }
            }
        }
    }

    fn cell(&mut self, node: Node, name: &[u8], value: u32) {
        match (node, name) {
            (Node::Bootloader, b"boot-mode") => {
                self.boot_mode = value;
                self.have_boot_mode = true;
            }
            (Node::Bootloader, b"partition") => {
                self.partition = value;
                self.have_partition = true;
            }
            (Node::Bootloader, b"rsts" | b"pm_rsts") => {
                self.rsts = value;
                self.have_rsts = true;
            }
            (Node::Power, b"power_reset") => {
                self.power_reset = value;
                self.have_power_reset = true;
            }
            (Node::BootloaderUsb, _) => {
                // Any single-cell USB property establishes that the node was present.
                self.have_usb = true;
                match name {
                    b"usb-version" => self.usb_version = value,
                    b"root-hub-port-number" => self.usb_port = value,
                    b"route-string" => self.usb_route = value,
                    b"lun" => self.usb_lun = value,
                    _ => {}
                }
            }
            (Node::Dma40, b"phandle") => self.dma40_phandle = value,
            (Node::Dma40, b"#dma-cells") => self.dma40_cells = value,
            (Node::Dma40, b"brcm,dma-channel-mask") => self.dma40_channel_mask = value,
            _ => {}
        }
    }
}
