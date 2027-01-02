// GPIO45 and PWM1 sequencing from drivers/sensors/fan_rp1.cpp at 96b915a6.
/* Raspberry Pi 5 cooling fan: FAN_PWM = RP1 GPIO45 = RP1 PWM1 channel 3.
 *
 * Register layout from Linux (raspberrypi/linux rpi-6.12.y):
 *  - drivers/pinctrl/pinctrl-rp1.c: io_bank @ RP1+0xd0000, sys_rio @ +0xe0000, pads @ +0xf0000; bank 2
 *    holds GPIO 34..53 at +0x8000 in each region (pads at +0x8004). Per pin: STATUS at j*8, CTRL at
 *    j*8+4 (FUNCSEL = bits 4:0; GPIO45: 0 = pwm1, 5 = SYS_RIO), pad at j*4 (bit 6 IE, bit 7 OD).
 *    RIO: OUT 0x0, OE 0x4, NOSYNC_IN 0x8, with atomic SET (+0x2000) and CLR (+0x3000) aliases.
 *  - drivers/pwm/pwm-rp1.c: PWM1 @ RP1+0x9c000. GLOBAL_CTRL 0x0 (bit n = channel n enable,
 *    bit 31 = SET_UPDATE), CHANNEL_CTRL(n) 0x14+n*16 (BIT8|BIT0 default mode, bit 3 = invert),
 *    RANGE(n) 0x18+n*16, DUTY(n) 0x20+n*16. Firmware RPM at +0x3c (rpm-offset in the Pi 5 DT).
 *  - drivers/clk/clk-rp1.c: clocks_main @ RP1+0x18000. CLK_PWM1_CTRL 0x84 (bit 11 ENABLE,
 *    AUXSRC bits 9:5; aux parent 2 = xosc 50 MHz), DIV_INT 0x88, DIV_FRAC 0x8c. rp1.dtsi assigns 50 MHz.
 *  - bcm2712-rpi-5-b.dts: pwms = <&rp1_pwm1 3 41566 PWM_POLARITY_INVERTED> (24 kHz, pin low = fan on),
 *    cooling-levels 0/75/125/175/250 at 50/60/67.5/75 C trips with 5 C hysteresis.
 */
#![forbid(unsafe_code)]

use super::Board;
use pectin_kernel_io_pages::IoPages;

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Bank {
    Gpio,
    Rio,
    Pads,
    Pwm,
    Clock,
}

use Bank::*;

#[derive(Clone, Copy)]
pub(crate) struct Register(Bank, u32);

impl Register {
    pub(crate) fn address(self) -> (Bank, usize) {
        (self.0, self.1 as usize)
    }
}

pub(crate) trait Registers {
    fn map(&mut self, bank: Bank, pages: &IoPages, bytes: u32) -> bool;
    fn read(&self, register: Register) -> u32;
    fn write(&self, register: Register, value: u32);
    fn delay(&self, us: u32);
}

const PIN: u32 = 45 - 34;
const BIT: u32 = 1 << PIN;
const GPIO_CTRL: Register = Register(Gpio, PIN * 8 + 4);
const FUNCSEL_MASK: u32 = 0x1f;
const SYS_RIO: u32 = 5;
const CLEAR_OUT: Register = Register(Rio, 0x3000);
const SET_OE: Register = Register(Rio, 0x2004);
const NOSYNC_IN: Register = Register(Rio, 0x08);
const PAD: Register = Register(Pads, 4 + PIN * 4);
const INPUT_ENABLE: u32 = 1 << 6;
const OUTPUT_DISABLE: u32 = 1 << 7;

const CHANNEL: u32 = 3;
const GLOBAL_CTRL: Register = Register(Pwm, 0);
const CHANNEL_CTRL: Register = Register(Pwm, 0x14 + CHANNEL * 16);
const RANGE: Register = Register(Pwm, 0x18 + CHANNEL * 16);
const DUTY: Register = Register(Pwm, 0x20 + CHANNEL * 16);
pub(super) const TACH: Register = Register(Pwm, 0x3c);
const DEFAULT_MODE: u32 = (1 << 8) | 1;
const INVERT: u32 = 1 << 3;
const SET_UPDATE: u32 = 1 << 31;

const PWM1_CTRL: Register = Register(Clock, 0x84);
const DIV_INT: Register = Register(Clock, 0x88);
const DIV_FRAC: Register = Register(Clock, 0x8c);
const ENABLE: u32 = 1 << 11;
const AUX_SRC_MASK: u32 = 0x3e0;
const XOSC: u32 = 2 << 5;

impl Board {
    fn map(&self, io: &mut impl Registers, bank: Bank, offset: u64) -> bool {
        // Include the atomic SET and CLR aliases in the RIO window.
        let bytes = if matches!(bank, Rio) { 0x4000 } else { 0x100 };
        let pages = IoPages::covering(self.base.wrapping_add(offset), bytes, self.page_mask);
        io.map(bank, &pages, bytes as u32)
    }

    pub(super) fn connect(&self, io: &mut impl Registers) -> bool {
        self.map(io, Gpio, 0xd8000)
            && self.map(io, Rio, 0xe8000)
            && self.map(io, Pads, 0xf8000)
            && io.read(GPIO_CTRL) != u32::MAX
            && io.read(PAD) != u32::MAX
    }

    pub(super) fn probe(&self, io: &mut impl Registers, range: u32, duty: u32) -> u32 {
        if !self.map(io, Pwm, 0x9c000) || !self.map(io, Clock, 0x18000) {
            return u32::MAX;
        }
        let global = io.read(GLOBAL_CTRL);
        let ctrl = io.read(PWM1_CTRL);
        // Never reprogram the shared clock under another PWM channel.
        if global & 7 != 0 || ctrl == u32::MAX {
            return u32::MAX;
        }
        let source = (ctrl & !(ENABLE | AUX_SRC_MASK)) | XOSC;
        io.write(PWM1_CTRL, ctrl & !ENABLE);
        io.delay(10);
        io.write(DIV_INT, 1);
        io.write(DIV_FRAC, 0);
        io.write(PWM1_CTRL, source);
        io.delay(10);
        io.write(PWM1_CTRL, source | ENABLE);
        io.delay(10);

        // Check the electrical path briefly, without an RPM sweep.
        io.write(CHANNEL_CTRL, DEFAULT_MODE | INVERT);
        io.write(RANGE, range);
        io.write(DUTY, duty);
        io.write(GLOBAL_CTRL, global | (1 << CHANNEL) | SET_UPDATE);
        io.write(GPIO_CTRL, io.read(GPIO_CTRL) & !FUNCSEL_MASK);
        io.delay(2000);
        high_permille(io)
    }
}

pub(super) fn full_cooling(io: &impl Registers) {
    io.write(CLEAR_OUT, BIT);
    io.write(SET_OE, BIT);
    let pad = io.read(PAD);
    io.write(PAD, (pad & !OUTPUT_DISABLE) | INPUT_ENABLE);
    let ctrl = io.read(GPIO_CTRL);
    io.write(GPIO_CTRL, (ctrl & !FUNCSEL_MASK) | SYS_RIO);
}

pub(super) fn set_ticks(io: &impl Registers, ticks: u32) {
    io.write(DUTY, ticks);
    io.write(GLOBAL_CTRL, io.read(GLOBAL_CTRL) | SET_UPDATE);
}

// Spread the samples over many 41.6 us PWM periods.
fn high_permille(io: &impl Registers) -> u32 {
    const SAMPLES: u32 = 4000;
    let mut high = 0;
    for i in 0..SAMPLES {
        if io.read(NOSYNC_IN) & BIT != 0 {
            high += 1;
        }
        if i & 63 == 63 {
            io.delay(3);
        }
    }
    high * 1000 / SAMPLES
}
