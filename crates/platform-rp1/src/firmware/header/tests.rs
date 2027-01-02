//! RP1 cases from tests/drivers/header_tree_test.cpp at 92d42049.
//! The local runner supplies each board's private firmware alongside the portable fixtures.
//! These same trees also supply the console, boot argument and DWC3 cases.

use super::Config;
use crate::firmware::{eth_interrupt, pcie1_msi, usb_interrupts};
use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::vec::Vec;

const PCIE: &CStr = c"/axi/pcie@1000120000";
const MIP: &CStr = c"/axi/msi-controller@1000130000";
const RP1: &CStr = c"/axi/pcie@1000120000/rp1";
const USB0: &CStr = c"/axi/pcie@1000120000/rp1/usb@200000";
const UART0: &CStr = c"/axi/pcie@1000120000/rp1/serial@30000";
const UART3: &CStr = c"/axi/pcie@1000120000/rp1/serial@3c000";
const I2C: &CStr = c"/axi/pcie@1000120000/rp1/i2c@74000";
const SPI: &CStr = c"/axi/pcie@1000120000/rp1/spi@50000";

#[derive(Default)]
struct Fixture(BTreeMap<&'static CStr, BTreeMap<&'static CStr, Vec<u8>>>);

impl Properties for Fixture {
    fn get(&self, node: &CStr, key: &CStr) -> Option<&[u8]> {
        self.0.get(node)?.get(key).map(Vec::as_slice)
    }
}

impl Fixture {
    fn set(&mut self, node: &'static CStr, key: &'static CStr, value: &[u8]) {
        self.0.entry(node).or_default().insert(key, value.to_vec());
    }

    fn set_cells(&mut self, node: &'static CStr, key: &'static CStr, values: &[u32]) {
        let bytes = values
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect();
        self.0.entry(node).or_default().insert(key, bytes);
    }
}

fn interrupts() -> Fixture {
    let mut tree = Fixture::default();
    tree.set_cells(
        c"/soc@107c000000/interrupt-controller@7fff9000",
        c"phandle",
        &[1],
    );
    tree.set_cells(MIP, c"phandle", &[0x2b]);
    tree.set(MIP, c"compatible", b"brcm,bcm2712-mip\0");
    tree.set_cells(
        MIP,
        c"reg",
        &[16, 0x130000, 0, 0xc0, 0xff, 0xfffff000, 0, 0x1000],
    );
    tree.set_cells(MIP, c"msi-ranges", &[1, 0, 128, 1, 64]);
    tree.set_cells(MIP, c"brcm,msi-offset", &[0]);
    tree.set(PCIE, c"status", b"okay\0");
    tree.set_cells(PCIE, c"msi-parent", &[0x2b]);
    tree.set_cells(
        PCIE,
        c"dma-ranges",
        &[
            0x2000000, 0, 0, 0x1f, 0, 0, 0x400000, 0x43000000, 16, 0, 0, 0, 16, 0, 0x3000000, 0xff,
            0xfffff000, 16, 0x130000, 0, 0x1000,
        ],
    );
    tree.set_cells(RP1, c"phandle", &[0x2c]);
    tree.set_cells(RP1, c"interrupt-parent", &[0x2c]);
    tree
}

#[test]
fn interrupt_routes() {
    let mut tree = interrupts();
    let pcie1 = c"/axi/pcie@1000110000";
    let mip1 = c"/axi/msi-controller@1000131000";
    tree.set(pcie1, c"status", b"disabled\0");
    tree.set(pcie1, c"compatible", b"brcm,bcm2712-pcie\0");
    tree.set_cells(pcie1, c"msi-parent", &[0x29]);
    tree.set_cells(mip1, c"phandle", &[0x29]);
    tree.set(mip1, c"compatible", b"brcm,bcm2712-mip\0");
    tree.set_cells(
        mip1,
        c"reg",
        &[16, 0x131000, 0, 0xc0, 0xff, 0xfffff000, 0, 0x1000],
    );
    tree.set_cells(mip1, c"msi-ranges", &[1, 0, 247, 1, 8]);
    tree.set_cells(mip1, c"brcm,msi-offset", &[8]);

    let eth = c"/axi/pcie@1000120000/rp1/ethernet@100000";
    tree.set(eth, c"status", b"okay\0");
    tree.set(eth, c"compatible", b"raspberrypi,rp1-gem\0cdns,macb\0");
    tree.set_cells(eth, c"interrupts", &[6, 4]);
    for (node, reg, irq) in [
        (USB0, 0x40200000, 31),
        (c"/axi/pcie@1000120000/rp1/usb@300000", 0x40300000, 36),
    ] {
        tree.set(node, c"status", b"okay\0");
        tree.set(node, c"compatible", b"snps,dwc3\0");
        tree.set(node, c"dr_mode", b"host\0");
        tree.set_cells(node, c"reg", &[0xc0, reg, 0, 0x100000]);
        tree.set_cells(node, c"interrupts", &[irq, 1]);
    }
    assert_eq!(usb_interrupts(&tree), 3);
    assert!(eth_interrupt(&tree) && pcie1_msi(&tree));
    tree.set_cells(USB0, c"interrupts", &[31, 4]);
    assert_eq!(usb_interrupts(&tree), 2);
    tree.set_cells(USB0, c"interrupts", &[31, 1]);
    tree.set_cells(MIP, c"msi-ranges", &[1, 0, 128, 1, 32]);
    assert_eq!(usb_interrupts(&tree), 0);
    assert!(!eth_interrupt(&tree));
}

fn header() -> Fixture {
    let mut tree = interrupts();
    let gpio = c"/axi/pcie@1000120000/rp1/gpio@d0000";
    tree.set_cells(gpio, c"phandle", &[0x32]);
    tree.set(gpio, c"status", b"okay\0");
    tree.set(gpio, c"compatible", b"raspberrypi,rp1-gpio\0");
    tree.set_cells(
        gpio,
        c"reg",
        &[
            0xc0, 0x400d0000, 0, 0xc000, 0xc0, 0x400e0000, 0, 0xc000, 0xc0, 0x400f0000, 0, 0xc000,
        ],
    );
    tree.set_cells(gpio, c"interrupts", &[0, 4, 1, 4, 2, 4]);
    for (node, handle) in [
        (c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart0_14_15", 0x2e),
        (c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart3_8_9", 0xc4),
        (c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_i2c1_2_3", 0x38),
        (c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_spi0_gpio9", 0x30),
        (
            c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_spi0_cs_gpio7",
            0x31,
        ),
    ] {
        tree.set_cells(node, c"phandle", &[handle]);
    }
    let osc = c"/clocks/clk_xosc";
    tree.set_cells(osc, c"phandle", &[0x2d]);
    tree.set_cells(osc, c"clock-frequency", &[50_000_000]);
    let clocks = c"/axi/pcie@1000120000/rp1/clocks@18000";
    tree.set_cells(clocks, c"phandle", &[2]);
    tree.set_cells(clocks, c"clocks", &[0x2d]);
    tree.set_cells(
        clocks,
        c"assigned-clocks",
        &[
            2, 0, 2, 1, 2, 3, 2, 9, 2, 16, 2, 4, 2, 10, 2, 12, 2, 6, 2, 13, 2, 31, 2, 32, 2, 29,
        ],
    );
    tree.set_cells(
        clocks,
        c"assigned-clock-rates",
        &[
            1_000_000_000,
            1_536_000_000,
            200_000_000,
            125_000_000,
            125_000_000,
            61_440_000,
            153_600_000,
            200_000_000,
            100_000_000,
            50_000_000,
            1_000_000,
            200_000_000,
            50_000_000,
        ],
    );

    for (uart, reg, irq) in [(UART0, 0x40030000, 25), (UART3, 0x4003c000, 44)] {
        tree.set(uart, c"status", b"disabled\0");
        tree.set(uart, c"compatible", b"arm,pl011-axi\0");
        tree.set_cells(uart, c"reg", &[0xc0, reg, 0, 0x100]);
        tree.set_cells(uart, c"interrupts", &[irq, 4]);
        tree.set_cells(uart, c"clocks", &[2, 15, 2, 6]);
    }
    tree.set_cells(UART0, c"pinctrl-0", &[0x2e]);
    tree.set(I2C, c"status", b"disabled\0");
    tree.set(I2C, c"compatible", b"snps,designware-i2c\0");
    tree.set_cells(I2C, c"reg", &[0xc0, 0x40074000, 0, 0x1000]);
    tree.set_cells(I2C, c"clocks", &[2, 12]);
    tree.set_cells(I2C, c"pinctrl-0", &[0x38]);
    tree.set_cells(I2C, c"clock-frequency", &[100_000]);
    tree.set(SPI, c"status", b"disabled\0");
    tree.set(SPI, c"compatible", b"snps,dw-apb-ssi\0");
    tree.set_cells(SPI, c"reg", &[0xc0, 0x40050000, 0, 0x130]);
    tree.set_cells(SPI, c"clocks", &[2, 12]);
    tree.set_cells(SPI, c"pinctrl-0", &[0x30, 0x31]);
    tree.set_cells(SPI, c"cs-gpios", &[0x32, 8, 1, 0x32, 7, 1]);
    for (node, index) in [
        (c"/axi/pcie@1000120000/rp1/spi@50000/spidev@0", 0),
        (c"/axi/pcie@1000120000/rp1/spi@50000/spidev@1", 1),
    ] {
        tree.set(node, c"compatible", b"spidev\0");
        tree.set_cells(node, c"reg", &[index]);
        tree.set_cells(node, c"spi-max-frequency", &[125_000_000]);
    }
    tree
}

fn discover(tree: &impl Properties, console: bool) -> Config {
    let mut config = Config::default();
    config.discover(tree, console, core::iter::empty());
    assert!(config.valid && config.interrupt_map);
    assert_eq!(config.bus_clock, 200_000_000);
    config
}

#[test]
fn default_header() {
    check_default(&header());
}

fn check_default(tree: &impl Properties) {
    let config = discover(tree, false);
    assert_eq!((config.uarts, config.i2c_hz, config.spi_hz[0]), (0, 0, 0));
    assert_eq!(config.reserved, 3);
}

fn enabled_header() -> Fixture {
    let mut tree = header();
    for node in [UART0, I2C, SPI] {
        tree.set(node, c"status", b"okay\0");
    }
    tree
}

#[test]
fn enabled_buses_and_console() {
    for (console, miswired, uarts) in [(false, false, 1), (true, false, 0), (false, true, 0)] {
        let mut tree = enabled_header();
        if miswired {
            tree.set_cells(UART0, c"pinctrl-0", &[0]);
        }
        check_enabled(&tree, console, uarts);
    }
}

fn check_enabled(tree: &impl Properties, console: bool, uarts: u8) {
    let config = discover(tree, console);
    assert_eq!(config.i2c_hz, 100_000);
    assert_eq!(config.spi_hz, [125_000_000; 2]);
    assert_eq!(
        (config.conflict, config.reserved, config.uarts),
        (0, 0xcf8f, uarts)
    );
}

#[test]
fn uart3_conflicts_with_spi() {
    let mut tree = enabled_header();
    tree.set(UART3, c"status", b"okay\0");
    check_conflict(&tree);
}

fn check_conflict(tree: &impl Properties) {
    let config = discover(tree, false);
    assert_eq!(config.i2c_hz, 100_000);
    assert_eq!(config.conflict, 3 << 8);
    assert_eq!(config.spi_hz, [0; 2]);
    assert_eq!(config.uarts, 1);
}

fn check_invalid_interrupts(bytes: &mut [u8]) {
    // The property slices borrow the original allocation. Drop each view before editing its last byte.
    let tree = Tree::from_bytes(bytes).unwrap();
    let irq = tree.get(USB0, c"interrupts").expect("USB0 interrupts");
    assert_eq!(irq.len(), 8);
    let kind = irq.as_ptr().addr() - bytes.as_ptr().addr() + 7;
    bytes[kind] = 4;
    assert_eq!(usb_interrupts(&Tree::from_bytes(bytes).unwrap()), 2);
    bytes[kind] = 1;

    let tree = Tree::from_bytes(bytes).unwrap();
    let map = tree.get(MIP, c"msi-ranges").expect("MIP0 MSI ranges");
    assert_eq!(map.len(), 20);
    let vectors = map.as_ptr().addr() - bytes.as_ptr().addr() + 19;
    bytes[vectors] = 32;
    let tree = Tree::from_bytes(bytes).unwrap();
    assert_eq!(usb_interrupts(&tree), 0);
    assert!(!eth_interrupt(&tree));
    bytes[vectors] = 64;
}

#[test]
#[ignore = "requires local Pi firmware via tests/drivers/run_header_tests.sh"]
fn firmware_tree() {
    let source = PathBuf::from(std::env::var_os("PECTIN_HEADER_DTB").expect("board firmware path"));
    let work =
        PathBuf::from(std::env::var_os("PECTIN_HEADER_FIXTURES").expect("fixture directory"));
    for case in ["default", "on", "debug", "conflict", "miswired", "disabled"] {
        let path = if case == "default" {
            source.clone()
        } else {
            work.join(case)
        };
        let mut bytes = Vec::new();
        File::open(&path)
            .expect("open firmware tree")
            .take(1 << 20)
            .read_to_end(&mut bytes)
            .expect("read firmware tree");
        let tree = Tree::from_bytes(&bytes).expect("bounded firmware tree");
        assert_eq!(usb_interrupts(&tree), 3, "{path:?}");
        assert!(eth_interrupt(&tree) && pcie1_msi(&tree), "{path:?}");

        for node in crate::firmware::USB_NODES {
            let tuning = pectin_platform_firmware::usb::Tuning::read(&tree, node);
            assert_eq!(
                (tuning.pipe_limit, tuning.tx_burst, tuning.tx_packets),
                (8, 8, 2)
            );
            assert!(tuning.rx_detect_p3_off && tuning.nak_fs && tuning.park_ss);
            assert!(!tuning.park_hs && tuning.park_fsls);
        }
        crate::boot::tests::check_console(&bytes, case);
        match case {
            "default" => {
                check_invalid_interrupts(&mut bytes);
                check_default(&Tree::from_bytes(&bytes).unwrap());
            }
            "on" => check_enabled(&tree, false, 1),
            "debug" => check_enabled(&tree, true, 0),
            "conflict" => check_conflict(&tree),
            "miswired" => check_enabled(&tree, false, 0),
            "disabled" => {} // Only the silent console and interrupt routes are checked.
            _ => unreachable!(),
        }
    }
}
