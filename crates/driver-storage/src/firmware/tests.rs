//! Startup disk cases from tests/drivers/run_bootdev_tests.sh and bootdev_host_test.cpp.
//! Feed the firmware properties directly. The Darwin suite supplies the real device trees.
use super::{Firmware, Node};
use crate::boot;
use core::ffi::CStr;
use core::mem::MaybeUninit;
use pectin_driver_block::gpt;
use std::{format, vec, vec::Vec};

const FWARGS: &str = "reboot=w coherent_pool=1M 8250.nr_uarts=1 pci=pcie_bus_safe \
                      cgroup_disable=memory numa_policy=interleave nvme.max_host_mem_size_mb=0";
const ROOT: &str = "d783299b-efe0-43b3-a507-b8c17eda6147";
const OTHER: &str = "471e34f4-86b2-4834-a009-65c6f35fa42a";
const ROOT_TEXT: &[u8; 37] = b"D783299B-EFE0-43B3-A507-B8C17EDA6147\0";

// The two uuid_parse results and independent on-disk bytes from the native fixture.
const ROOT_GPT: [u8; 16] = 0x9b2983d7_e0ef_b343_a507_b8c17eda6147_u128.to_be_bytes();
const OTHER_GPT: [u8; 16] = 0xf4341e47_b286_3448_a009_65c6f35fa42a_u128.to_be_bytes();

fn parse(input: &[u8; 37], out: &mut [u8; 16]) -> bool {
    *out = match core::str::from_utf8(&input[..36]).unwrap() {
        ROOT => 0xd783299b_efe0_43b3_a507_b8c17eda6147_u128.to_be_bytes(),
        OTHER => 0x471e34f4_86b2_4834_a009_65c6f35fa42a_u128.to_be_bytes(),
        _ => return false,
    };
    true
}

fn empty() -> Firmware {
    Firmware {
        boot_mode: 0,
        partition: 0,
        rsts: 0,
        power_reset: 0,
        usb_version: 0,
        usb_port: 0,
        usb_route: 0,
        usb_lun: 0,
        hdmi: Default::default(),
        dma40_phandle: 0,
        dma40_cells: 0,
        dma40_channel_mask: 0,
        canonical: [0; 16],
        gpt: [0; 16],
        text: [0; 37],
        eth_mac: [0; 6],
        have_boot_mode: false,
        have_partition: false,
        have_rsts: false,
        have_power_reset: false,
        have_usb: false,
        recorded: false,
        record_malformed: false,
        dma40_compatible: false,
        have_eth_mac: false,
    }
}

fn startup(mode: u32, args: &str) -> Firmware {
    let mut firmware = empty();
    let args = format!("{FWARGS} {args}\0");
    firmware.property(Node::Chosen, b"bootargs", args.as_bytes(), parse);
    firmware.property(Node::Bootloader, b"boot-mode", &mode.to_be_bytes(), parse);
    firmware.property(Node::Bootloader, b"partition", &1u32.to_be_bytes(), parse);
    firmware.property(Node::Bootloader, b"tryboot", &0u32.to_be_bytes(), parse);
    if mode == 4 {
        for (name, value) in [
            (&b"usb-version"[..], 3u32),
            (b"route-string", 0),
            (b"root-hub-port-number", 2),
            (b"lun", 0),
        ] {
            firmware.property(Node::BootloaderUsb, name, &value.to_be_bytes(), parse);
        }
    }
    firmware
}

fn early(firmware: &Firmware, apfs: bool, guid: Option<[u8; 16]>) -> bool {
    let holds_root = firmware.recorded
        && guid.is_some_and(|guid| {
            let kind = if apfs {
                0xef57347c_0000_aa11_aa11_00306543ecac_u128
            } else {
                0xa2a0d0eb_e5b9_3344_87c0_68b6b72699c7_u128
            };
            let mut entry = [0; 32];
            entry[..16].copy_from_slice(&kind.to_be_bytes());
            entry[16..].copy_from_slice(&guid);
            gpt::root_entry(&entry, &firmware.gpt)
        });
    boot::publish_sd(firmware.boot_mode, firmware.recorded, apfs, holds_root)
}

#[test]
fn usb_recorded() {
    let usb = startup(
        4,
        &format!(" console=ttyAMA10,115200 quiet root=PARTUUID={ROOT}"),
    );
    assert!(usb.have_boot_mode && usb.have_partition);
    assert_eq!((usb.boot_mode, usb.partition), (4, 1));
    assert!(usb.have_usb);
    assert_eq!(
        (usb.usb_version, usb.usb_port, usb.usb_route, usb.usb_lun),
        (3, 2, 0, 0)
    );
    assert!(usb.recorded);
    assert_eq!(&usb.text, ROOT_TEXT);
    // The USB and DT_BOOT_UUID cases in run_bootdev_tests.sh use the same tree.
    assert_eq!(boot::mode_name(usb.boot_mode), c"USB mass storage");
    let mut xml = [0; 256];
    let length = boot::root_matching(&usb.text, false, false, &mut xml).unwrap();
    assert_eq!(
        &xml[..length as usize],
        b"<dict><key>IOProviderClass</key><string>IOMedia</string><key>IOPropertyMatch</key>\
          <dict><key>UUID</key><string>D783299B-EFE0-43B3-A507-B8C17EDA6147</string></dict></dict>\0"
    );
    assert_eq!(
        boot::root_matching(&usb.text, false, true, &mut xml),
        Err(c"boot-uuid")
    );
    assert!(!early(&usb, true, None));
    assert!(!early(&usb, true, Some(ROOT_GPT)));
}

#[test]
fn nvme_defers_cloned_sd() {
    let nvme = startup(6, &format!("root=PARTUUID={ROOT}"));
    assert!(!early(&nvme, true, Some(ROOT_GPT)));
}

#[test]
fn sd_requires_the_recorded_apfs_partition() {
    let sd = startup(1, &format!("root=PARTUUID={ROOT}"));
    assert!(early(&sd, true, Some(ROOT_GPT)));
    assert!(!early(&sd, true, Some(OTHER_GPT)));
    assert!(!early(&sd, false, Some(ROOT_GPT)));
}

#[test]
fn no_record() {
    let usb = startup(4, "");
    assert!(!usb.recorded);
    assert!(!early(&usb, true, None));
    let sd = startup(1, "");
    assert!(early(&sd, true, None));
    assert!(!early(&sd, false, None));
    assert!(early(&empty(), true, None));

    // The empty Stage-1 handover, wrong length and oversized range from the native harness.
    assert_eq!(
        super::mapping(Some(&[0; 16]), 16384).err(),
        Some(c"the firmware handed over no valid FDT in x0 (Stage-1 left firmware-fdt empty)")
    );
    assert_eq!(
        super::mapping(None, 16384).err(),
        Some(c"/chosen firmware-fdt has the wrong size")
    );
    let mut range = [0; 16];
    range[..8].copy_from_slice(&16384u64.to_le_bytes());
    range[8..].copy_from_slice(&0x20_0000u64.to_le_bytes());
    assert_eq!(
        super::mapping(Some(&range), 16384).err(),
        Some(c"firmware-fdt range is invalid")
    );
}

#[test]
fn malformed_and_mbr_records() {
    let malformed = startup(4, &format!(" root=PARTUUID={ROOT}-extra"));
    assert!(malformed.record_malformed);
    assert!(!early(&malformed, true, None));
    assert!(!startup(4, " root=PARTUUID=6c586e13-02").recorded);
}

#[test]
fn last_record_wins() {
    let usb = startup(4, &format!(" root=PARTUUID={OTHER} root=PARTUUID={ROOT}"));
    assert!(usb.recorded);
    assert_eq!(&usb.text, ROOT_TEXT);
}

// Encode the devices.dts subtree from run_bootdev_tests.sh as a v17 FDT.
// Keep the real tree walk, including the transitions between bus children.
#[derive(Default)]
struct Fdt {
    structure: Vec<u8>,
    strings: Vec<u8>,
}

impl Fdt {
    fn padded(&mut self, bytes: &[u8]) {
        self.structure.extend(bytes);
        self.structure
            .resize(self.structure.len().next_multiple_of(4), 0);
    }

    fn begin(&mut self, name: &CStr) {
        self.structure.extend(1u32.to_be_bytes());
        self.padded(name.to_bytes_with_nul());
    }

    fn property(&mut self, key: &CStr, value: &[u8]) {
        self.structure.extend(3u32.to_be_bytes());
        self.structure.extend((value.len() as u32).to_be_bytes());
        self.structure
            .extend((self.strings.len() as u32).to_be_bytes());
        self.padded(value);
        self.strings.extend(key.to_bytes_with_nul());
    }

    fn end(&mut self) {
        self.structure.extend(2u32.to_be_bytes());
    }

    fn finish(mut self) -> Vec<u8> {
        self.structure.extend(9u32.to_be_bytes());
        let structure = self.structure.len() as u32;
        let strings = self.strings.len() as u32;
        // Ten header words followed by one empty reservation.
        let header = [
            0xd00d_feed,
            56 + structure + strings,
            56,
            56 + structure,
            40,
            17,
            16,
            0,
            strings,
            structure,
        ];
        let mut tree: Vec<_> = header.into_iter().flat_map(u32::to_be_bytes).collect();
        tree.extend([0; 16]);
        tree.extend(self.structure);
        tree.extend(self.strings);
        tree
    }
}

#[test]
fn declared_header_targets() {
    let mut tree = Fdt::default();
    for node in [c"", c"axi", c"pcie@1000120000", c"rp1"] {
        tree.begin(node);
    }
    tree.begin(c"i2c@74000");
    tree.property(c"status", b"okay\0");
    for (node, address, compatible) in [
        (c"sensor@44", 0x44u32, c"test,sensor"),
        (c"disabled@45", 0x45, c"test,disabled"),
        (c"invalid@78", 0x78, c"test,invalid"),
        (c"a@46", 0x46, c"test,a"),
        (c"b@46", 0x46, c"test,b"),
    ] {
        tree.begin(node);
        tree.property(c"reg", &address.to_be_bytes());
        tree.property(c"compatible", compatible.to_bytes_with_nul());
        if address == 0x45 {
            tree.property(c"status", b"disabled\0");
        }
        tree.end();
    }
    tree.end();
    tree.begin(c"spi@50000");
    tree.property(c"status", b"okay\0");
    for (node, index) in [(c"spidev@0", 0u32), (c"spidev@1", 1)] {
        tree.begin(node);
        tree.property(c"compatible", b"spidev\0");
        tree.property(c"reg", &index.to_be_bytes());
        tree.property(c"spi-max-frequency", &125_000_000u32.to_be_bytes());
        if index == 0 {
            tree.property(c"status", b"disabled\0");
        }
        tree.end();
    }
    tree.begin(c"display@0");
    tree.property(c"reg", &0u32.to_be_bytes());
    tree.property(c"compatible", b"test,display\0");
    tree.property(c"spi-max-frequency", &4_000_000u32.to_be_bytes());
    tree.property(c"spi-cpol", &[]);
    tree.property(c"spi-cpha", &[]);
    tree.end();
    tree.end();
    for _ in 0..4 {
        tree.end();
    }

    let mut slots = [const { MaybeUninit::uninit() }; 8];
    let mut available = slots.iter_mut();
    let mut targets = None;
    empty()
        .collect(&tree.finish(), parse, &mut targets, || available.next())
        .unwrap();
    // The FDT has been freed. Only records with a nonempty name are published.
    let mut devices = vec![];
    let mut next = targets.as_deref();
    while let Some(target) = next {
        if target.compatible[0] != 0 {
            let name = CStr::from_bytes_until_nul(&target.compatible).unwrap();
            devices.push((target.spi, target.address, name, target.hz, target.mode));
        }
        next = target.next.as_deref();
    }
    devices.sort_unstable();
    assert_eq!(
        devices,
        [
            (false, 0x44, c"test,sensor", 0, 0),
            (true, 0, c"test,display", 4_000_000, 3),
        ]
    );
}
