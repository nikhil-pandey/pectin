//! Independent SDIO2 and CYW43455 register model from tests/wifi/test_wifi_sdio_link.cpp at 6a2d43a1.
#![forbid(unsafe_code)]

use crate::sdio_host::{Bank, Bus, Event, Host};

const CONTROLLER: u64 = 0x1001100000;
const GPIO_DATA: u64 = 0x107d508504;
const WL_ON: u32 = 1 << 28;
const DAT0: u32 = 1 << 20;
const S18: u32 = 1 << 24;

struct Board {
    asks_for_switch: bool,
    holds_dat0: bool,
    switch_works: bool,
    revision: u8,
    uhs: u8,
    registers: [u8; 0x600],
    cccr: [u8; 0x120],
    cis: [u8; 0x200],
    gpio: u32,
    status: u32,
    powered: bool,
    dat0_high: bool,
    card_1v8: bool,
    stuck: bool,
    power_ups: u32,
    switches: u32,
    offered_switch: bool,
    time: u64,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            asks_for_switch: false,
            holds_dat0: true,
            switch_works: true,
            revision: 0x43,
            uhs: 4,
            registers: [0; 0x600],
            cccr: [0; 0x120],
            cis: [0; 0x200],
            gpio: 0,
            status: 0,
            powered: false,
            dat0_high: true,
            card_1v8: false,
            stuck: false,
            power_ups: 0,
            switches: 0,
            offered_switch: false,
            time: 0,
        }
    }
}

impl Board {
    fn load(&self, offset: usize, width: usize) -> u32 {
        let mut word = [0; 4];
        word[..width].copy_from_slice(&self.registers[offset..offset + width]);
        u32::from_le_bytes(word)
    }
    fn store(&mut self, offset: usize, width: usize, value: u32) {
        self.registers[offset..offset + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    fn mode(&self) -> u32 {
        self.load(0x3e, 2) & 7
    }
    fn signaling(&self) -> bool {
        self.load(0x3e, 2) & 8 != 0
    }
    fn clock_on(&self) -> bool {
        self.load(0x2c, 2) & 4 != 0
    }

    fn power_up(&mut self) {
        self.power_ups += 1;
        self.dat0_high = true;
        self.card_1v8 = false;
        self.stuck = false;
        self.cccr[0] = self.revision;
        for i in [2, 3, 7] {
            self.cccr[i] = 0;
        }
        self.cccr[0x13] = 1;
        self.cccr[0x14] = self.uhs;
        for pointer in [9, 0x109] {
            self.cccr[pointer + 1] = 0x10;
        }
        let list = [0x20, 4, 0xd0, 0x02, 0x45, 0x43, 0x22, 4, 0, 0, 2, 0, 0xff];
        self.cis[..list.len()].copy_from_slice(&list);
    }

    fn function_register(&self, address: usize) -> u8 {
        match address {
            0x1000..0x1200 => self.cis[address - 0x1000],
            0x2000..0x2040 => match address - 0x2000 {
                0 => 0x22,
                1 => 28,
                2 => 1,
                15 => 2,
                30 => 0xff,
                _ => 0,
            },
            0x10a | 0x20a => 0x20,
            _ => self.cccr.get(address).copied().unwrap_or(0),
        }
    }

    fn command(&mut self, word: u32) {
        let index = (word >> 24) & 0x3f;
        let arg = self.load(8, 4);
        if !self.powered || self.stuck || !self.clock_on() || self.card_1v8 != self.signaling() {
            self.status |= 1 << 16;
            return;
        }
        let response = match index {
            5 => {
                self.offered_switch = arg & S18 != 0;
                0xb0ff_ff00
                    | if self.offered_switch && self.asks_for_switch {
                        S18
                    } else {
                        0
                    }
            }
            11 => {
                assert!(self.offered_switch && self.asks_for_switch && arg == 0);
                self.switches += 1;
                self.stuck = true;
                if self.holds_dat0 {
                    self.dat0_high = false;
                }
                0
            }
            3 => 0x0001_0000,
            52 => {
                let address = ((arg >> 9) & 0x1ffff) as usize;
                if arg >> 31 != 0 {
                    let value = arg as u8;
                    if address == 0x13 {
                        assert_eq!(self.load(0x2c, 2) >> 8, 250);
                    } // Still at 400 kHz.
                    if let Some(register) = self.cccr.get_mut(address) {
                        *register = value;
                    }
                    if address == 2 {
                        self.cccr[3] = value;
                    }
                    u32::from(value)
                } else {
                    u32::from(self.function_register(address))
                }
            }
            _ => 0,
        };
        self.store(0x10, 4, response);
        self.status |= 1;
        if index == 7 {
            self.status |= 2;
        }
    }

    fn read(&self, address: u64, width: usize) -> u32 {
        if address == GPIO_DATA {
            return self.gpio;
        }
        if !(CONTROLLER..CONTROLLER + self.registers.len() as u64).contains(&address) {
            return 0;
        }
        let offset = (address - CONTROLLER) as usize;
        match offset {
            0x24 => {
                if self.dat0_high {
                    DAT0
                } else {
                    0
                }
            }
            0x30 => self.status,
            0x40 => 1 << 21,
            _ => self.load(offset, width),
        }
    }

    fn write(&mut self, address: u64, width: usize, value: u32) {
        if address == GPIO_DATA {
            let on = value & WL_ON != 0;
            if on && !self.powered {
                self.power_up();
            }
            self.gpio = value;
            self.powered = on;
            return;
        }
        if !(CONTROLLER..CONTROLLER + self.registers.len() as u64).contains(&address) {
            return;
        }
        let offset = (address - CONTROLLER) as usize;
        if offset == 0x30 {
            self.status &= !value;
            return;
        }
        if offset == 0x3e {
            assert!(!self.clock_on() || value & 7 == self.mode());
        }
        if offset == 0x2c {
            let was_on = self.clock_on();
            if value & (1 << 24) != 0 {
                self.store(0x3e, 2, 0);
            }
            self.store(offset, width, (value & 0x00ff_ffff) | ((value & 1) << 1));
            if !was_on
                && self.clock_on()
                && self.stuck
                && !self.dat0_high
                && self.signaling()
                && self.switch_works
            {
                self.dat0_high = true;
                self.card_1v8 = true;
                self.stuck = false;
            }
            return;
        }
        self.store(offset, width, value);
        if offset == 0x0c {
            self.command(value);
        }
    }

    fn check(&self, ddr: bool) {
        assert_eq!(self.mode(), if ddr { 4 } else { 1 });
        assert_eq!(self.cccr[0x13] & 0x0e, if ddr { 8 } else { 2 });
        assert_eq!(self.cccr[7] & 3, 2);
        assert_eq!(self.load(0x28, 2) & 6, 6);
        assert!(self.clock_on());
        assert_eq!(self.load(0x2c, 2) >> 8, 2); // 200 MHz / (2 * 2).
    }
}

impl Bus for Board {
    fn map(&mut self, bank: Bank) -> bool {
        bank.range().0 != 0
    }
    fn read32(&self, bank: Bank, offset: u32) -> u32 {
        self.read(bank.range().0 + u64::from(offset), 4)
    }
    fn write32(&mut self, bank: Bank, offset: u32, value: u32) {
        self.write(bank.range().0 + u64::from(offset), 4, value);
    }
    fn read16(&self, offset: u32) -> u16 {
        self.read(Bank::Controller.range().0 + u64::from(offset), 2) as u16
    }
    fn write16(&mut self, offset: u32, value: u16) {
        self.write(
            Bank::Controller.range().0 + u64::from(offset),
            2,
            u32::from(value),
        );
    }
    fn now(&self) -> u64 {
        self.time
    }
    fn sleep_ms(&mut self, ms: u32) {
        self.time += u64::from(ms) * 1000;
    }
    fn delay_us(&mut self, us: u32) {
        self.time += u64::from(us);
    }
    fn log(&self, _: Event) {}
    fn allocate_dma(&mut self) -> bool {
        false
    }
    fn release_dma(&mut self) {}
}

fn link(prepare: impl FnOnce(&mut Board), ddr: bool, switches: u32, power_ups: u32, level: bool) {
    let mut host = Host::<Board>::default();
    prepare(&mut host.bus);
    host.initialize(false).unwrap();
    assert_eq!(host.device, 0x4345);
    host.bus.check(ddr);
    assert_eq!(
        (host.bus.switches, host.bus.power_ups),
        (switches, power_ups)
    );
    assert_eq!(host.bus.signaling(), level);
    assert!(host.bus.now() < 1_000_000);
    host.restart().unwrap();
    host.bus.check(ddr);
    assert_eq!(host.bus.power_ups, power_ups + 1);
    assert_eq!(host.bus.signaling(), level);
    host.shutdown();
}

#[test]
fn voltage_switch_and_restart() {
    link(|_| {}, true, 0, 1, false);
    link(|board| board.asks_for_switch = true, true, 1, 1, true);
    link(
        |board| {
            board.asks_for_switch = true;
            board.holds_dat0 = false;
        },
        false,
        1,
        2,
        false,
    );
    link(
        |board| {
            board.asks_for_switch = true;
            board.switch_works = false;
        },
        false,
        1,
        2,
        false,
    );
    link(|board| board.uhs = 3, false, 0, 1, false);
    link(|board| board.revision = 0x32, false, 0, 1, false);
}
