//! DWC3 properties from drivers/usb/dwc3_tree.hpp at 1d1bf1e6.
#![forbid(unsafe_code)]

use crate::Properties;
use core::ffi::CStr;

// RP1 device tree snps,* properties. Absent fields leave the reset values intact.
#[derive(Default)]
pub struct Tuning {
    pub pipe_limit: u8,
    pub tx_burst: u8,
    pub tx_packets: u8,
    pub rx_detect_p3_off: bool,
    pub nak_fs: bool,
    pub park_ss: bool,
    pub park_hs: bool,
    pub park_fsls: bool,
}

impl Tuning {
    pub fn read(tree: &impl Properties, node: &CStr) -> Self {
        let byte = |key| match tree.get(node, key) {
            Some([value]) => *value,
            _ => 0,
        };
        let has = |key| tree.get(node, key).is_some();
        Self {
            pipe_limit: byte(c"snps,axi-pipe-limit"),
            tx_burst: byte(c"snps,tx-max-burst"),
            tx_packets: byte(c"snps,tx-thr-num-pkt"),
            rx_detect_p3_off: has(c"snps,dis_rxdet_inp3_quirk"),
            nak_fs: has(c"snps,enhanced-nak-fs-quirk"),
            park_ss: has(c"snps,parkmode-disable-ss-quirk"),
            park_hs: has(c"snps,parkmode-disable-hs-quirk"),
            park_fsls: has(c"snps,parkmode-disable-fsls-quirk"),
        }
    }
}
