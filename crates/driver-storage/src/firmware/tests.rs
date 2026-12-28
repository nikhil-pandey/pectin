//! Startup disk cases from tests/drivers/run_bootdev_tests.sh and bootdev_host_test.cpp.
//! Feed the firmware properties directly. The native suite supplies the real device trees.
use super::{Firmware, Node};
use crate::{boot, gpt};
use std::format;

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
