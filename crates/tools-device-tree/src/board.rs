//! Pi 5 edits to the 26B131 Apple DeviceTree from kernel/pack.py at da19de3.
//! Only the hardware values already supplied by that packer belong here.

use crate::{nvram, tree::DeviceTree, usb::add_usb_bridge};

const ROOT: &str = "/device-tree";
const CHOSEN: &str = "/device-tree/chosen";
const MAP: &str = "/device-tree/chosen/memory-map";
const PRODUCT: &str = "/device-tree/product";
const BUS: &str = "/device-tree/arm-io";
const GIC: &str = "/device-tree/arm-io/gic";
const CPU: &str = "/device-tree/cpus";
const BUS_BASE: u64 = 1 << 36;

pub struct Configuration<'a> {
    pub physical: u64,
    pub dram_size: u64,
    pub managed: u64,
    pub panic_address: u64,
    pub panic_size: u32,
    pub trust_address: u64,
    pub trust_size: u64,
    pub framebuffer: u64,
    pub framebuffer_size: u64,
    pub ramdisk_address: u64,
    pub ramdisk_size: u64,
    pub frame_address: u64,
    pub uart_address: u64,
    pub frequency: u32,
    pub keep_rtc: bool,
    pub hevc: bool,
    pub wifi: bool,
    pub seed: &'a [u8; 256],
    pub policy: &'a [u8],
    pub product: &'a [u8],
    pub soc: &'a [u8],
    pub boot_uuid: &'a [u8],
    pub bluetooth: &'a [u8; 24],
    pub wifi_firmware: &'a [u8],
}

fn region(address: u64, size: u64) -> [[u8; 8]; 2] {
    [address.to_le_bytes(), size.to_le_bytes()]
}

impl Configuration<'_> {
    pub fn apply(&self, tree: &mut DeviceTree) -> Result<bool, String> {
        tree.put_u32(ROOT, "clock-frequency", self.frequency)?;
        tree.put(ROOT, "platform-name", b"vma2macos\0")?;
        tree.put_u64(CHOSEN, "dram-base", self.physical)?;
        tree.put_u64(CHOSEN, "dram-size", self.dram_size)?;
        tree.put(CHOSEN, "dram-type", b"LPDDR4X\0")?;
        tree.put(CHOSEN, "random-seed", self.seed)?;
        tree.put_u32(CHOSEN, "protected-data-access", 0)?;
        tree.put_u32(CHOSEN, "sepfw-load-at-boot", 0)?;

        // XNU takes picoseconds here. Scale 1 overrides the VM template's zero scale
        // so the debug acknowledgement timeout stays at one second at either clock rate.
        let timeouts = "/device-tree/chosen/machine-timeouts";
        tree.put_u64(timeouts, "debug-ack", 1_000_000_000_000)?;
        tree.put_u32(timeouts, "debug-ack-scale", 1)?;
        if !self.policy.is_empty() {
            if self.policy.len() != 8 {
                return Err("Invalid policy record size".into());
            }
            tree.put("/device-tree/chosen/asmb", "lp-sip0", self.policy)?;
        }
        if !self.product.is_empty() {
            tree.put(PRODUCT, "product-name", self.product)?;
            tree.put(PRODUCT, "product-description", self.product)?;
        }
        if !self.soc.is_empty() {
            tree.put(PRODUCT, "product-soc-name", self.soc)?;
        }
        tree.remove("/device-tree/defaults", "has-xart");
        tree.remove("/device-tree/defaults", "force-sep-nonce");
        tree.remove("/device-tree/filesystems-props", "isc_size");
        self.memory(tree)?;
        self.cpus(tree)?;
        self.bus(tree)?;

        // DumpPanic assumes a panic-log namespace is available if this VM-only node exists.
        let removed_util = tree.detach("/device-tree/product/util")?;
        if !self.boot_uuid.is_empty() {
            tree.put(CHOSEN, "boot-uuid", self.boot_uuid)?;
        }
        tree.detach("/device-tree/port-virtual-1")?;
        self.providers(tree)?;
        // Stage 1 fills the reserved firmware address and length before the kernel starts.
        tree.put(CHOSEN, "firmware-fdt", [0; 16])?;
        tree.put(CHOSEN, "pi5-bluetooth-hcd", self.bluetooth)?;
        if !self.wifi_firmware.is_empty() {
            tree.put(CHOSEN, "pi5-wifi-firmware", self.wifi_firmware)?;
        }
        Ok(removed_util)
    }

    fn memory(&self, tree: &mut DeviceTree) -> Result<(), String> {
        // macOS removes the proxy once read. The driver starts from the second copy.
        let bank = nvram::empty_bank();
        tree.put(CHOSEN, "nvram-proxy-data", bank.as_slice())?;
        tree.put(CHOSEN, "pectin-nvram-bank", bank.as_slice())?;
        tree.put_u32(CHOSEN, "nvram-bank-size", nvram::BANK_SIZE as u32)?;
        tree.put_u32(CHOSEN, "nvram-bank-count", 1)?;
        tree.put_u32(CHOSEN, "nvram-current-bank", 0)?;
        tree.put_u32(CHOSEN, "nvram-total-size", nvram::BANK_SIZE as u32)?;
        tree.put(
            "/device-tree/memory",
            "reg",
            region(self.physical, self.managed).as_flattened(),
        )?;
        // XNU needs panic storage inside real DRAM and above the managed region.
        tree.put(
            "/device-tree/pram",
            "reg",
            region(self.panic_address, self.panic_size.into()).as_flattened(),
        )?;
        tree.put_u32(CHOSEN, "embedded-panic-log-size", self.panic_size)?;
        tree.put(
            MAP,
            "TrustCache",
            region(self.trust_address, self.trust_size).as_flattened(),
        )?;
        tree.put(
            MAP,
            "Framebuffer",
            region(self.framebuffer, self.framebuffer_size).as_flattened(),
        )?;
        if self.ramdisk_size != 0 {
            tree.put_u64(CHOSEN, "boot-ramdmg-size", self.ramdisk_size)?;
            tree.put(
                CHOSEN,
                "boot-ramdmg-extents",
                region(self.ramdisk_address, self.ramdisk_size).as_flattened(),
            )?;
            // Match the existing restore volume independent of APFS and USB/NVMe arrival order.
            let uuid = "D10C5F4D-49C2-499F-96A2-16C7463AC473";
            tree.put(CHOSEN, "apfs-preboot-uuid", format!("{uuid}\0"))?;
            tree.put(
                CHOSEN,
                "root-matching",
                format!(
                    "<dict><key>IOProviderClass</key><string>AppleAPFSVolume</string>\
                 <key>IOPropertyMatch</key><dict><key>UUID</key>\
                 <string>{uuid}</string></dict></dict>\0"
                ),
            )?;
        }
        Ok(())
    }

    fn cpus(&self, tree: &mut DeviceTree) -> Result<(), String> {
        // The monitor exposes four logical CPUs including any parked cores.
        for path in tree.children(CPU).ok_or("Missing CPU node")?.to_vec() {
            if let Some(number) = path
                .rsplit('/')
                .next()
                .and_then(|leaf| leaf.strip_prefix("cpu"))
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
                && number.parse::<u64>().unwrap_or(u64::MAX) >= 4
            {
                tree.detach(&path)?;
            }
        }
        for index in 0..4 {
            let path = format!("{CPU}/cpu{index}");
            tree.put_u64(&path, "timebase-frequency", self.frequency.into())?;
            tree.put_u64(&path, "clock-frequency", 2_400_000_000)?;
            tree.put_u64(&path, "fixed-frequency", self.frequency.into())?;
            tree.put(
                &path,
                "state",
                if index == 0 {
                    b"running\0"
                } else {
                    b"waiting\0"
                },
            )?;
        }
        Ok(())
    }

    fn bus(&self, tree: &mut DeviceTree) -> Result<(), String> {
        tree.put(
            BUS,
            "ranges",
            [0, BUS_BASE, BUS_BASE].map(u64::to_le_bytes).as_flattened(),
        )?;
        tree.put(GIC, "compatible", b"ARM,gicv2\0")?;
        let rtc = "/device-tree/arm-io/pl031-rtc";
        if !self.keep_rtc {
            tree.detach(rtc)?;
        }
        let uart = self
            .uart_address
            .checked_sub(BUS_BASE)
            .ok_or("Invalid UART address")?;
        tree.put(
            "/device-tree/arm-io/uart0",
            "reg",
            region(uart, 4096).as_flattened(),
        )?;
        tree.put(
            GIC,
            "reg",
            [0x7fff9000, 4096, 0x7fffa000, 8192]
                .map(u64::to_le_bytes)
                .as_flattened(),
        )?;
        if self.keep_rtc {
            tree.put(rtc, "reg", region(0x7c003000, 4096).as_flattened())?;
        }
        // The VM-only IOSurface mapper would write to unowned BCM2712 address space.
        for name in [
            "pcie",
            "aes",
            "avp-ctrr",
            "avp-rtc",
            "avp-sealed-registers",
            "gfx",
            "iosurface-mapper",
            "pl061-buttons",
            "pvpanic",
        ] {
            tree.detach(&format!("{BUS}/{name}"))?;
        }
        add_usb_bridge(tree, self.frame_address)
    }

    fn providers(&self, tree: &mut DeviceTree) -> Result<(), String> {
        let display = tree.replace_child(BUS, "disp0")?;
        tree.put(&display, "device_type", b"display-subsystem\0")?;
        tree.put(&display, "compatible", b"pectin,pi5-display\0")?;

        let parent = tree
            .get(GIC, "AAPL,phandle")
            .ok_or("Missing GIC phandle")?
            .to_vec();
        if self.hevc && tree.contains("/device-tree/arm-io/hevc") {
            return Err("duplicate HEVC interrupt provider".into());
        }
        let mut provider = |name: &str, compatible: &str, registers: &[u64], interrupts: &[u32]| {
            let path = tree.replace_child(BUS, name)?;
            tree.put(&path, "compatible", format!("{compatible}\0"))?;
            tree.put(
                &path,
                "reg",
                registers
                    .iter()
                    .flat_map(|n| n.to_le_bytes())
                    .collect::<Vec<_>>(),
            )?;
            tree.put(&path, "interrupt-parent", &parent)?;
            tree.put(
                &path,
                "interrupts",
                interrupts
                    .iter()
                    .flat_map(|n| n.to_le_bytes())
                    .collect::<Vec<_>>(),
            )
        };
        // The V3D HUB interrupt precedes CORE0. The MIP0 bank supplies eleven edge
        // vectors for RP1, UARTs, Ethernet, CSI and the expansion buses. MIP1 serves NVMe.
        provider(
            "v3d",
            "pectin,pi5-v3d",
            &[0x02000000, 0x4000, 0x02008000, 0x6000],
            &[282, 1, 281, 1],
        )?;
        let mip: Vec<_> = (160..171).flat_map(|irq| [irq, 0]).collect();
        provider("rp1-msi", "brcm,bcm2712-mip", &[0x130000, 0xc0], &mip)?;
        provider("nvme-msi", "brcm,bcm2712-mip", &[0x131000, 0xc0], &[287, 0])?;
        if self.hevc {
            provider(
                "hevc",
                "pectin,pi5-hevc",
                &[0x800000, 0x10000, 0x840000, 0x1000],
                &[130, 1],
            )?;
        }
        if self.wifi {
            provider(
                "sdio2",
                "brcm,bcm2712-sdhci",
                &[0x01100000, 0x600],
                &[306, 1],
            )?;
        }
        provider("uarta", "brcm,bcm7271-uart", &[0x7d50c000, 0x20], &[308, 1])?;
        provider("mmc0", "brcm,bcm2712-sdhci", &[0xfff000, 0x260], &[305, 1])?;
        provider(
            "mailbox",
            "brcm,bcm2835-mbox",
            &[0x7c013880, 0x40],
            &[65, 1],
        )?;
        provider(
            "gio-intc",
            "brcm,bcm7271-l2-intc",
            &[0x7d508400, 0x10],
            &[276, 1],
        )?;
        provider("dma10", "brcm,bcm2712-dma", &[0x10600, 0x600], &[122, 1])?;
        provider(
            "hvs-intc",
            "brcm,bcm2711-l2-intc",
            &[0x7c502000, 0x30],
            &[129, 1],
        )?;
        provider(
            "hdmi-intc",
            "brcm,bcm2711-l2-intc",
            &[0x7d510600, 0x30],
            &[271, 1],
        )
    }
}
