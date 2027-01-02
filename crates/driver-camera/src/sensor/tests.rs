//! Sensor, D-PHY and CSI register cases from tests/drivers/cam_rp1_host_test.cpp
//! at d1d7cff2. Keep the fixture offsets independent of the driver constants.
#![forbid(unsafe_code)]

use super::{Probe, configure, probe};
use crate::capture::{self, Bus, Layout, Receiver, Setup, Target};
use crate::i2c::{Master, State, Status};
use core::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::vec::Vec;

#[derive(Default)]
struct Device {
    short_address: bool,
    registers: BTreeMap<u16, u8>,
}

#[derive(Default)]
struct DesignWare {
    control: u32,
    target: u32,
    enable: u32,
    standard_high: u32,
    standard_low: u32,
    fast_high: u32,
    fast_low: u32,
    hold: u32,
    spike: u32,
    interrupt: u32,
    abort: u32,
    devices: BTreeMap<u8, Device>,
    tx: Vec<u8>,
    rx: VecDeque<u8>,
    cursor: u16,
    restarts: u32,
    stops: u32,
}

impl DesignWare {
    fn attach(&mut self, address: u8, short_address: bool, registers: &[(u16, u8)]) {
        self.devices.insert(
            address,
            Device {
                short_address,
                registers: registers.iter().copied().collect(),
            },
        );
    }

    fn nack(&mut self) {
        self.interrupt |= 1 << 6;
        self.abort |= 1;
    }

    fn flush(&mut self) {
        let Some(device) = self.devices.get_mut(&((self.target & 0x7f) as u8)) else {
            self.nack();
            self.tx.clear();
            return;
        };
        let length = if device.short_address { 1 } else { 2 };
        if self.tx.len() >= length {
            self.cursor = if device.short_address {
                u16::from(self.tx[0])
            } else {
                u16::from_be_bytes([self.tx[0], self.tx[1]])
            };
            for (i, &value) in self.tx[length..].iter().enumerate() {
                device
                    .registers
                    .insert(self.cursor.wrapping_add(i as u16), value);
            }
        }
        self.tx.clear();
    }

    fn command(&mut self, value: u32) {
        if value & (1 << 10) != 0 {
            self.restarts += 1;
        }
        if value & (1 << 8) != 0 {
            if !self.tx.is_empty() {
                self.flush();
            }
            if let Some(device) = self.devices.get(&((self.target & 0x7f) as u8)) {
                self.rx
                    .push_back(*device.registers.get(&self.cursor).unwrap_or(&0));
                self.cursor = self.cursor.wrapping_add(1);
            } else {
                self.nack();
            }
        } else {
            self.tx.push(value as u8);
        }
        if value & (1 << 9) != 0 {
            self.stops += 1;
            if !self.tx.is_empty() {
                self.flush();
            }
        }
    }
}

impl Bus for RefCell<DesignWare> {
    fn read(&self, reg: u32) -> u32 {
        let mut bus = self.borrow_mut();
        match reg {
            0x00 => bus.control,
            0x04 => bus.target,
            0x6c => bus.enable,
            0x9c => bus.enable & 1,
            0x34 => bus.interrupt,
            0x80 => bus.abort,
            0x40 => {
                bus.interrupt = 0;
                bus.abort = 0;
                0
            }
            0x54 => {
                bus.interrupt &= !(1 << 6);
                bus.abort = 0;
                0
            }
            0x70 => 6 | (u32::from(!bus.rx.is_empty()) << 3),
            0x10 => u32::from(bus.rx.pop_front().expect("read past the RX FIFO")),
            _ => 0,
        }
    }

    fn write(&self, reg: u32, value: u32) {
        let mut bus = self.borrow_mut();
        match reg {
            0x00 => bus.control = value,
            0x04 => bus.target = value,
            0x6c => bus.enable = value & 1,
            0x14 => bus.standard_high = value,
            0x18 => bus.standard_low = value,
            0x1c => bus.fast_high = value,
            0x20 => bus.fast_low = value,
            0x7c => bus.hold = value,
            0xa0 => bus.spike = value,
            0x10 => bus.command(value),
            _ => {}
        }
    }

    fn delay(&self, _: u32) {}
}

fn controller() -> State {
    State {
        clock: 200_000_000,
        last_abort: 0,
        address: 0xff,
        fast_mode: false,
    }
}

#[test]
fn timing_and_abort_recovery() {
    let bus = RefCell::new(DesignWare::default());
    bus.borrow_mut().attach(0x10, false, &[]);
    bus.borrow_mut().attach(0x0c, true, &[(2, 0xa5)]);
    let mut master = Master {
        bus: &bus,
        state: &mut controller(),
    };
    assert!(master.init(false));
    {
        let device = bus.borrow();
        assert_eq!((device.standard_high, device.standard_low), (843, 1139));
        assert_eq!((device.fast_high, device.fast_low), (163, 319));
        assert_eq!((device.spike, device.hold), (10, 60));
    }
    assert_eq!(probe(&mut master).id, 0);
    assert_ne!(master.state.last_abort & 1, 0);
    bus.borrow_mut()
        .devices
        .get_mut(&0x10)
        .unwrap()
        .registers
        .extend([(0, 2), (1, 0x19)]);
    let result = probe(&mut master);
    assert_eq!((result.id, result.raw), (1, 0x0219));
    assert_eq!(master.state.last_abort, 0);
    assert!(bus.borrow().restarts >= 1);
    assert!(bus.borrow().stops >= 2);
}

fn identify(devices: DesignWare) -> Probe {
    let mut master = Master {
        bus: &RefCell::new(devices),
        state: &mut controller(),
    };
    assert!(master.init(false));
    probe(&mut master)
}

fn imx219() -> Layout {
    let bus = RefCell::new(DesignWare::default());
    bus.borrow_mut().attach(0x10, false, &[(0, 2), (1, 0x19)]);
    let mut master = Master {
        bus: &bus,
        state: &mut controller(),
    };
    assert!(master.init(false));
    let result = probe(&mut master);
    assert_eq!((result.id, result.raw), (1, 0x0219));
    assert!(result.entry.unwrap().ready);

    let first = configure(&mut master, result.id, 0, false);
    assert!(first.status == Status::Ok);
    let byte = |address| {
        bus.borrow().devices[&0x10]
            .registers
            .get(&address)
            .copied()
            .unwrap_or(0)
    };
    let word = |reg: u16| u16::from_be_bytes([byte(reg), byte(reg + 1)]);
    assert_eq!(byte(0x0100), 0); // Standby
    assert_eq!(byte(0x0114), 1); // Two lanes
    assert_eq!((byte(0x018c), byte(0x018d)), (10, 10));
    assert_eq!(byte(0x0309), 10);
    assert_eq!(word(0x012a), 24 * 256);
    assert_eq!(word(0x0306), 57);
    assert_eq!(word(0x030c), 114);
    assert_eq!(word(0x0158), 256);
    assert_eq!((byte(0x30eb), byte(0x479b)), (9, 14));
    assert_eq!((word(0x016c), word(0x016e)), (1640, 1232));
    assert_eq!((word(0x0160), word(0x0162)), (1763, 3448));
    assert_eq!((byte(0x0174), byte(0x0175)), (1, 1));

    let second = configure(&mut master, result.id, 1, true);
    assert!(second.status == Status::Ok);
    assert_eq!((word(0x016c), word(0x016e)), (1280, 720));
    assert_eq!((word(0x0164), word(0x0166)), (360, 360 + 2560 - 1));
    assert_eq!(word(0x0600), 2);
    first.layout
}

#[test]
fn sensor_probe_and_receiver() {
    assert_eq!(identify(DesignWare::default()).id, 0);
    let layout = imx219();

    let mut bus = DesignWare::default();
    bus.attach(0x36, false, &[(0x300a, 0x56), (0x300b, 0x47)]);
    let sensor = identify(bus);
    assert_eq!((sensor.id, sensor.raw), (2, 0x5647));

    let mut bus = DesignWare::default();
    bus.attach(0x1a, false, &[(0x0016, 7), (0x0017, 8)]);
    bus.attach(0x0c, true, &[(2, 0)]);
    let sensor = identify(bus);
    assert_eq!((sensor.id, sensor.raw), (3, 0x0708));
    assert!(sensor.vcm);

    let mut bus = DesignWare::default();
    bus.attach(0x1a, false, &[(0x0016, 4), (0x0017, 0x77)]);
    let sensor = identify(bus);
    assert_eq!((sensor.id, sensor.raw), (4, 0x0477));
    assert!(!sensor.vcm);

    for mono in [false, true] {
        let mut bus = DesignWare::default();
        let high = if mono { 0xca } else { 0x4a };
        bus.attach(0x1a, false, &[(0x3148, 0), (0x3149, high)]);
        let sensor = identify(bus);
        assert_eq!((sensor.id, sensor.mono), (5, mono));
    }
    dphy_and_csi2(layout);
}

#[derive(Default)]
struct Phy {
    log: Vec<(u32, u32)>,
    ctrl0: u32,
    ctrl1: u32,
    latched: u8,
    test_registers: BTreeMap<u8, u8>,
}

impl Bus for RefCell<Phy> {
    fn read(&self, reg: u32) -> u32 {
        let phy = self.borrow();
        match reg {
            0x50 => phy.ctrl0,
            0x54 => {
                let byte = *phy.test_registers.get(&phy.latched).unwrap_or(&0);
                (phy.ctrl1 & !0xff00) | (u32::from(byte) << 8)
            }
            _ => 0,
        }
    }

    fn write(&self, reg: u32, value: u32) {
        let mut phy = self.borrow_mut();
        phy.log.push((reg, value));
        if reg == 0x54 {
            phy.ctrl1 = value;
        } else if reg == 0x50 {
            let was_high = phy.ctrl0 & 2 != 0;
            let high = value & 2 != 0;
            let test_enable = phy.ctrl1 & (1 << 16) != 0;
            let byte = phy.ctrl1 as u8;
            // Falling clock with TESTEN latches an address. Rising clock
            // without TESTEN writes the data at that address.
            if was_high && !high && test_enable {
                phy.latched = byte;
            } else if !was_high && high && !test_enable {
                let address = phy.latched;
                phy.test_registers.insert(address, byte);
            }
            phy.ctrl0 = value;
        }
    }

    fn delay(&self, _: u32) {}
}

struct Csi {
    writes: RefCell<Vec<(u32, u32)>>,
    status: Cell<u32>,
}

impl Csi {
    fn new() -> Self {
        Self {
            writes: RefCell::default(),
            status: Cell::new(1 << 4),
        }
    }
}

impl Bus for Csi {
    fn read(&self, reg: u32) -> u32 {
        if reg == 0 { self.status.get() } else { 0 }
    }

    fn write(&self, reg: u32, value: u32) {
        if reg == 0 {
            self.status.set(self.status.get() & !value);
        } else {
            self.writes.borrow_mut().push((reg, value));
        }
    }

    fn delay(&self, _: u32) {}
}

// The three native camera buses share one interface with separate register files.
impl Bus for &dyn Bus {
    fn read(&self, reg: u32) -> u32 {
        (**self).read(reg)
    }

    fn write(&self, reg: u32, value: u32) {
        (**self).write(reg, value);
    }

    fn delay(&self, us: u32) {
        (**self).delay(us);
    }
}

fn dphy_and_csi2(layout: Layout) {
    let phy = RefCell::new(Phy::default());
    let mipi = Csi::new();
    let startup = Csi::new();
    let receiver: Receiver<&dyn Bus> = Receiver {
        mipi: &mipi,
        phy: &phy,
        csi: &startup,
    };
    let mut setup = Setup {
        first: Target {
            physical: 0x12345670,
            stride: layout.stride,
            bytes: layout.bytes,
        },
        lanes: 2,
        mhz: 0x800001c8,
        width: 1640,
        height: 1232,
        packet_type: 0x2b,
    };
    let mut code = 0;
    assert!(!receiver.start(&setup, &mut code).ready);
    assert!(phy.borrow().log.is_empty());
    setup.mhz = 456;
    let armed = receiver.start(&setup, &mut code);
    assert!(armed.ready);
    assert_eq!(code, 0x29);
    {
        let phy = phy.borrow();
        assert_eq!(phy.test_registers[&0x44], 0x29 << 1);
        assert!(phy.log.len() >= 10);
        assert_eq!(
            &phy.log[phy.log.len() - 3..],
            &[(0x40, 1), (0x44, 1), (0x08, u32::MAX)]
        );
    }

    let csi = Csi::new();
    let stride = layout.stride;
    let size = stride * 1232;
    assert_eq!(stride, 2048 + 64);
    let slots = [
        Target {
            physical: 0,
            stride: 0,
            bytes: 0,
        },
        setup.first,
    ];
    capture::advance(
        &csi,
        || 0,
        |index| {
            let slot = &slots[index as usize];
            Target {
                physical: slot.physical,
                stride: slot.stride,
                bytes: slot.bytes,
            }
        },
    );
    let latch = [
        (0x30, stride >> 4),
        (0x34, size >> 4),
        (0x3c, 1),
        (0x2c, 0x01234567),
    ];
    assert_eq!(csi.writes.take(), latch);

    // Skip three idle writes, the IRQ mask, control and QoS. The fixture
    // handles the write-one-to-clear status register separately.
    let control = 0x2000f581;
    assert_eq!(armed.control, control);
    assert_eq!(
        &startup.writes.borrow()[6..],
        &[
            (0x44, 0),
            (0x40, (1232 << 16) | 1640),
            (0x28, control),
            latch[0],
            latch[1],
            latch[2],
            latch[3],
        ]
    );

    let stop = Receiver {
        csi: &csi as &dyn Bus,
        ..receiver
    };
    for channel in [0, 1] {
        stop.stop(channel, false);
        let base = 0x40 * channel;
        assert_eq!(
            csi.writes.take(),
            [(base + 0x28, 8), (base + 0x2c, 0), (base + 0x2c, 0)]
        );
    }
}
