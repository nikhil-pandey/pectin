//! Expansion header discovery from platform/bcm2712/header_config.hpp at fa7c578.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_firmware::{Properties, cells};

use super::{PCIE2, RP1, supports_msi};

#[cfg(test)]
mod tests;

const GPIO: &CStr = c"/axi/pcie@1000120000/rp1/gpio@d0000";
const CLOCKS: &CStr = c"/axi/pcie@1000120000/rp1/clocks@18000";
const OSCILLATOR: &CStr = c"/clocks/clk_xosc";
const I2C: &CStr = c"/axi/pcie@1000120000/rp1/i2c@74000";
const SPI: &CStr = c"/axi/pcie@1000120000/rp1/spi@50000";
pub const I2C_PINS: u32 = 3 << 2;
pub const SPI_PINS: u32 = 31 << 7;

struct Uart {
    node: &'static CStr,
    data: &'static CStr,
    flow: &'static CStr,
}

const UARTS: [Uart; 5] = [
    Uart {
        node: c"/axi/pcie@1000120000/rp1/serial@30000",
        data: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart0_14_15",
        flow: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart0_ctsrts_16_17",
    },
    Uart {
        node: c"/axi/pcie@1000120000/rp1/serial@34000",
        data: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart1_0_1",
        flow: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart1_ctsrts_2_3",
    },
    Uart {
        node: c"/axi/pcie@1000120000/rp1/serial@38000",
        data: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart2_4_5",
        flow: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart2_ctsrts_6_7",
    },
    Uart {
        node: c"/axi/pcie@1000120000/rp1/serial@3c000",
        data: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart3_8_9",
        flow: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart3_ctsrts_10_11",
    },
    Uart {
        node: c"/axi/pcie@1000120000/rp1/serial@40000",
        data: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart4_12_13",
        flow: c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_uart4_ctsrts_14_15",
    },
];

/// RP1 UART0 starts at GPIO14. UART1 through UART4 use four-pin groups.
pub fn uart_pins(index: usize, flow: bool) -> u32 {
    let tx = match index {
        0 => 14,
        1..=4 => (index - 1) * 4,
        _ => return 0,
    };
    (if flow { 15 } else { 3 }) << tx
}

fn number(tree: &impl Properties, node: &CStr, key: &CStr) -> u32 {
    tree.get(node, key)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .unwrap_or_default()
}

fn rate(tree: &impl Properties, clock: u32) -> u32 {
    let id = tree.ph(CLOCKS);
    let clocks = tree.get(CLOCKS, c"assigned-clocks").unwrap_or_default();
    let rates = tree
        .get(CLOCKS, c"assigned-clock-rates")
        .unwrap_or_default();
    if id == 0
        || rates.is_empty()
        || !rates.len().is_multiple_of(4)
        || clocks.len() != rates.len() * 2
    {
        return 0;
    }
    let (pairs, _) = clocks.as_chunks::<8>();
    let (values, _) = rates.as_chunks::<4>();
    for (pair, rate) in pairs.iter().zip(values) {
        if cells(pair, &[id, clock]) {
            return u32::from_be_bytes(*rate);
        }
    }
    0
}

// The native driver owns the target list following these fields.
#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Config {
    pub reserved: u32,
    pub conflict: u32,
    pub bus_clock: u32,
    pub i2c_hz: u32,
    pub spi_hz: [u32; 2],
    pub uarts: u8,
    pub flow: u8,
    pub valid: bool,
    pub interrupt_map: bool,
}

const _: () = {
    assert!(size_of::<Config>() == 28 && align_of::<Config>() == 4);
    assert!(offset_of!(Config, reserved) == 0 && offset_of!(Config, conflict) == 4);
    assert!(offset_of!(Config, bus_clock) == 8 && offset_of!(Config, i2c_hz) == 12);
    assert!(offset_of!(Config, spi_hz) == 16 && offset_of!(Config, uarts) == 24);
    assert!(offset_of!(Config, flow) == 25 && offset_of!(Config, valid) == 26);
    assert!(offset_of!(Config, interrupt_map) == 27);
};

impl Config {
    pub fn reserve(&mut self, pins: u32) {
        self.conflict |= self.reserved & pins;
        self.reserved |= pins;
    }

    pub fn resolve(&mut self) {
        if self.conflict & SPI_PINS != 0 {
            self.spi_hz = [0; 2];
        }
        if self.conflict & I2C_PINS != 0 {
            self.i2c_hz = 0;
        }
        for index in 0..UARTS.len() {
            let bit = 1 << index;
            if self.conflict & uart_pins(index, self.flow & bit != 0) != 0 {
                self.uarts &= !bit;
            }
        }
    }

    fn serial(&mut self, tree: &impl Properties, console: bool, clock: u32, uart_clock: bool) {
        if console {
            self.reserve(uart_pins(0, false));
        }
        for (index, uart) in UARTS.iter().enumerate() {
            let node = uart.node;
            if !tree.enabled(node) || tree.get(node, c"reg").is_none() || (index == 0 && console) {
                continue;
            }
            let mux = tree.get(node, c"pinctrl-0").unwrap_or_default();
            let pair = tree.ph(uart.data);
            let extra = tree.ph(uart.flow);
            let flow = extra != 0 && cells(mux, &[pair, extra]);
            // Reserve the requested pins even if the UART fails validation.
            self.reserve(uart_pins(index, flow));
            let source = if index == 0 { 25 } else { 41 + index as u32 };
            let address = 0x4003_0000 + 0x4000 * index as u32;
            if !uart_clock
                || !tree.cells(node, c"interrupts", &[source, 4])
                || pair == 0
                || (!flow && !cells(mux, &[pair]))
                || !tree.text(node, c"compatible", b"arm,pl011-axi\0")
                || !tree.cells(node, c"reg", &[0xc0, address, 0, 0x100])
                || !tree.cells(node, c"clocks", &[clock, 15, clock, 6])
            {
                continue;
            }
            self.uarts |= 1 << index;
            if flow {
                self.flow |= 1 << index;
            }
        }
        // ID_SD and ID_SC are reserved for HAT discovery unless assigned to UART1.
        self.reserved |= 3;
    }

    fn i2c(&mut self, tree: &impl Properties, clock: u32) {
        if !tree.enabled(I2C) || tree.get(I2C, c"reg").is_none() {
            return;
        }
        self.reserve(I2C_PINS);
        let group = tree.ph(c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_i2c1_2_3");
        let hz = number(tree, I2C, c"clock-frequency");
        if group != 0
            && self.bus_clock != 0
            && matches!(hz, 100000 | 400000)
            && tree.text(I2C, c"compatible", b"snps,designware-i2c\0")
            && tree.cells(I2C, c"pinctrl-0", &[group])
            && tree.cells(I2C, c"clocks", &[clock, 12])
            && tree.cells(I2C, c"reg", &[0xc0, 0x40074000, 0, 0x1000])
        {
            self.i2c_hz = hz;
        }
    }

    fn spi(
        &mut self,
        tree: &impl Properties,
        gpio: u32,
        clock: u32,
        targets: impl Iterator<Item = (u8, u32)> + Clone,
    ) {
        if !tree.enabled(SPI) || tree.get(SPI, c"reg").is_none() {
            return;
        }
        self.reserve(SPI_PINS);
        let lines = tree.ph(c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_spi0_gpio9");
        let cs = tree.ph(c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_spi0_cs_gpio7");
        if lines == 0
            || cs == 0
            || self.bus_clock == 0
            || !tree.text(SPI, c"compatible", b"snps,dw-apb-ssi\0")
            || !tree.cells(SPI, c"reg", &[0xc0, 0x40050000, 0, 0x130])
            || !tree.cells(SPI, c"clocks", &[clock, 12])
            || !tree.cells(SPI, c"pinctrl-0", &[lines, cs])
            || !tree.cells(SPI, c"cs-gpios", &[gpio, 8, 1, gpio, 7, 1])
        {
            return;
        }
        let nodes = [
            c"/axi/pcie@1000120000/rp1/spi@50000/spidev@0",
            c"/axi/pcie@1000120000/rp1/spi@50000/spidev@1",
        ];
        for (index, node) in nodes.into_iter().enumerate() {
            let hz = &mut self.spi_hz[index];
            if tree.enabled(node)
                && tree.cells(node, c"reg", &[index as u32])
                && tree.text(node, c"compatible", b"spidev\0")
            {
                *hz = number(tree, node, c"spi-max-frequency");
            }
            for (address, frequency) in targets.clone() {
                if usize::from(address) == index {
                    // A chip select must have exactly one enabled owner.
                    *hz = if *hz == 0 { frequency } else { 0 };
                }
            }
        }
    }

    pub fn discover(
        &mut self,
        tree: &impl Properties,
        console: bool,
        targets: impl Iterator<Item = (u8, u32)> + Clone,
    ) {
        let gpio = tree.ph(GPIO);
        let clock = tree.ph(CLOCKS);
        if gpio == 0
            || clock == 0
            || !tree.enabled(PCIE2)
            || !tree.enabled(RP1)
            || !tree.enabled(GPIO)
            || !tree.enabled(CLOCKS)
            || !tree.text(GPIO, c"compatible", b"raspberrypi,rp1-gpio\0")
            || !tree.cells(
                GPIO,
                c"reg",
                &[
                    0xc0, 0x400d0000, 0, 0xc000, 0xc0, 0x400e0000, 0, 0xc000, 0xc0, 0x400f0000, 0,
                    0xc000,
                ],
            )
        {
            return;
        }
        self.valid = true;
        self.interrupt_map =
            supports_msi(tree) && tree.cells(GPIO, c"interrupts", &[0, 4, 1, 4, 2, 4]);
        let oscillator = tree.ph(OSCILLATOR);
        let uart_clock = oscillator != 0
            && tree.cells(CLOCKS, c"clocks", &[oscillator])
            && tree.cells(OSCILLATOR, c"clock-frequency", &[50_000_000]);
        self.bus_clock = rate(tree, 12);
        self.serial(tree, console, clock, uart_clock);
        self.i2c(tree, clock);
        self.spi(tree, gpio, clock, targets);
        self.resolve();
    }
}
