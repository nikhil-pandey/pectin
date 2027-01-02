//! Controller cases from tests/drivers/usb_controller_test.cpp at d70ea55f.

use super::{Register, Registers, Tuning, dwc3, prepare_handoff, probe, valid};
use core::cell::Cell;

struct Io {
    data: [Cell<u32>; 0x10000 / 4],
    reads: Cell<u32>,
    writes: Cell<u32>,
    operational: u32,
}

impl Io {
    fn new() -> Self {
        Self {
            data: [const { Cell::new(0) }; 0x10000 / 4],
            reads: Cell::new(0),
            writes: Cell::new(0),
            operational: 0,
        }
    }

    // Use literal byte offsets for the fixture and the driver's register
    // conversion for every access made by the probe and reset sequence.
    fn at(&self, offset: u32) -> &Cell<u32> {
        assert!(offset < 0x10000 && offset & 3 == 0);
        &self.data[offset as usize / 4]
    }
}

impl Registers for Io {
    fn read(&self, register: Register) -> u32 {
        self.reads.set(self.reads.get() + 1);
        self.at(register.offset(self.operational)).get()
    }

    fn write(&self, register: Register, value: u32) {
        self.writes.set(self.writes.get() + 1);
        self.at(register.offset(self.operational)).set(value);
    }
}

const UNTUNED: Tuning = Tuning {
    pipe_limit: 0,
    tx_burst: 0,
    tx_packets: 0,
    rx_detect_p3_off: false,
    nak_fs: false,
    park_ss: false,
    park_hs: false,
    park_fsls: false,
};

#[test]
fn capabilities() {
    let io = Io::new();
    for length in 0..256 {
        io.at(0).set(0x0110_0000 | length);
        io.reads.set(0);
        let caps = probe(&io, UNTUNED);
        let accepted = valid(caps.operational, caps.version);
        assert_eq!(accepted, (32..=128).contains(&length));
        if !accepted {
            assert_eq!(io.reads.get(), 1);
        }
    }
    for first in [0xffff_0040, 0x40] {
        io.at(0).set(first);
        let caps = probe(&io, UNTUNED);
        assert!(!valid(caps.operational, caps.version));
    }
    io.at(0).set(0x0110_0040);
    for count in 0..=0x7ff {
        io.at(4).set(0xff00_00ff | (count << 8));
        io.at(0x18).set(0x567f);
        let caps = probe(&io, UNTUNED);
        assert_eq!(caps.interrupters, count);
        assert_eq!(caps.runtime, 0x5660);
    }
}

#[test]
fn handoff() {
    let mut io = Io::new();
    io.at(0).set(0x0110_0040);
    io.operational = probe(&io, UNTUNED).operational;
    let cmd = io.at(0x40);
    let status = io.at(0x44);
    let elapsed = Cell::new(0);
    let progress = Cell::new(false);
    let delay = |us| {
        elapsed.set(elapsed.get() + us);
        if !progress.get() {
            return;
        }
        if us == 100 {
            assert_eq!(cmd.get(), 0);
            status.set(1);
        } else if cmd.get() == 2 {
            cmd.set(0);
            status.set(0x801); // HCRST cleared before CNR.
        } else {
            status.set(1);
        }
    };

    cmd.set(u32::MAX);
    assert!(!prepare_handoff(&io, delay));
    assert_eq!(io.writes.get(), 0);
    cmd.set(0x40d);
    status.set(0x800);
    assert!(!prepare_handoff(&io, delay));
    assert_eq!(io.writes.get(), 0);
    status.set(0x18);
    assert!(!prepare_handoff(&io, delay));
    assert_eq!(elapsed.get(), 20_000);
    assert_eq!(io.writes.get(), 1);
    assert_eq!(cmd.get(), 0);
    status.set(1);
    elapsed.set(0);
    assert!(!prepare_handoff(&io, delay));
    assert_eq!(elapsed.get(), 500_000);
    assert_eq!(cmd.get(), 2);
    status.set(0x18);
    cmd.set(0x40d);
    elapsed.set(0);
    progress.set(true);
    assert!(prepare_handoff(&io, delay));
    assert_eq!(elapsed.get(), 2100);
    assert_eq!(status.get(), 1);
    assert_eq!(cmd.get(), 0);
}

fn controller(id: u32) -> Io {
    let io = Io::new();
    io.at(0).set(0x0110_0040);
    io.at(4).set(0x1400_0020);
    io.at(0x18).set(0x81f);
    io.at(0xc120).set(id);
    io
}

#[test]
fn configure() {
    for family in [0, 0x5533, 0x3331] {
        let io = controller(family << 16);
        for offset in [0xc110, 0xc100, 0xc104] {
            io.at(offset).set(u32::MAX);
        }
        let caps = probe(&io, UNTUNED);
        assert_eq!(dwc3(caps.synopsys), family != 0);
        if family != 0 {
            assert_eq!(io.writes.get(), 2);
            assert_eq!(io.at(0xc110).get(), 0xffff_dfff);
            assert_eq!(io.at(0xc100).get(), 0xffff_ff0e);
            assert_eq!(io.at(0xc104).get(), u32::MAX);
        } else {
            assert_eq!(io.writes.get(), 0);
        }
    }
}

#[test]
fn tune() {
    const RP1: Tuning = Tuning {
        pipe_limit: 8,
        tx_burst: 8,
        tx_packets: 2,
        rx_detect_p3_off: true,
        nak_fs: true,
        park_ss: true,
        park_hs: false,
        park_fsls: true,
    };
    for id in [0x5533_240a, 0x5533_330a, 0x3331_0000] {
        let io = controller(id);
        io.at(0xc104).set(u32::MAX);
        io.at(0xc108).set(u32::MAX);
        probe(&io, RP1);
        assert_eq!((io.at(0xc104).get() >> 8) & 15, 7);
        assert_eq!(io.at(0xc2c0).get(), 1 << 28);
        let usb31 = id >> 16 == 0x3331;
        let parked = usb31 || id & 0xffff >= 0x250a;
        let bits = (1 << 19) | (1 << 17) | (1 << 15);
        assert_eq!(io.at(0xc11c).get(), if parked { bits } else { 0 });
        let threshold = if usb31 {
            !(31 << 21) & !(31 << 16) | (2 << 21) | (8 << 16)
        } else {
            !(15 << 24) & !(255 << 16) | (2 << 24) | (8 << 16)
        };
        assert_eq!(io.at(0xc108).get(), threshold);

        let wide = Tuning {
            pipe_limit: 17,
            tx_packets: if usb31 { 32 } else { 16 },
            ..RP1
        };
        io.at(0xc104).set(0);
        io.at(0xc108).set(0);
        probe(&io, wide);
        assert_eq!(io.at(0xc104).get(), 0);
        assert_eq!(io.at(0xc108).get(), 0);
    }
}
