//! BAR7 and MSI-X cases from tests/drivers/rp1_test.cpp at 3eb82d8a.
use super::{MIP_BASE, Registers, Route, map_message_window};
use core::cell::Cell;

struct Host {
    words: [Cell<u32>; 0x412c / 4],
    writes: Cell<usize>,
}

impl Host {
    fn new() -> Self {
        Self {
            words: [const { Cell::new(0) }; 0x412c / 4],
            writes: Cell::new(0),
        }
    }
}

impl Registers for Host {
    fn read(&self, offset: u32) -> u32 {
        self.words[offset as usize / 4].get()
    }

    fn write(&self, offset: u32, value: u32) {
        let next = self.writes.get();
        assert_eq!(offset, [0x40f0, 0x40ec, 0x4128, 0x4124][next]);
        self.writes.set(next + 1);
        self.words[offset as usize / 4].set(value);
    }
}

#[test]
fn message_window() {
    let host = Host::new();
    assert!(map_message_window(&host, MIP_BASE));
    assert_eq!(host.read(0x40ec), 0xffff_f01c);
    assert_eq!(host.read(0x40f0), 0xff);
    assert_eq!(host.read(0x4124), 0x130001);
    assert_eq!(host.read(0x4128), 0x10);
    for offset in [0x40ec, 0x40f0, 0x4124, 0x4128] {
        let busy = Host::new();
        busy.words[offset / 4].set(1);
        assert!(!map_message_window(&busy, MIP_BASE));
        assert_eq!(busy.writes.get(), 0);
    }
}

struct Bank {
    words: [Cell<u32>; 0x1000 / 4],
    read_only: Option<u32>,
}

impl Bank {
    fn new() -> Self {
        Self {
            words: [const { Cell::new(0) }; 0x1000 / 4],
            read_only: None,
        }
    }
}

impl Registers for Bank {
    fn read(&self, offset: u32) -> u32 {
        self.words[offset as usize / 4].get()
    }

    fn write(&self, offset: u32, value: u32) {
        if self.read_only != Some(offset) {
            self.words[offset as usize / 4].set(value);
        }
    }
}

struct Banks {
    table: Bank,
    bridge: Bank,
    mip: Bank,
}

impl Banks {
    fn new() -> Self {
        let table = Bank::new();
        let mip = Bank::new();
        for line in 0..64 {
            table.write(line * 16 + 12, 1);
        }
        mip.write(0x40, u32::MAX);
        mip.write(0x50, u32::MAX);
        Self {
            table,
            bridge: Bank::new(),
            mip,
        }
    }

    fn program(&self, entries: u32, line: u32, vector: u32, level: bool, lines: u32) -> bool {
        Route {
            entries,
            line,
            vector,
            level,
            lines,
        }
        .program(&self.table, &self.bridge, &self.mip)
    }
}

#[test]
fn edge_and_level_routes_across_both_banks() {
    let mut banks = Banks::new();
    assert!(banks.program(64, 0, 0, true, 1));
    assert!(!banks.program(33, 31, 31, false, 4));
    assert_eq!(banks.table.read(16 * 31 + 12), 1);
    banks.table.read_only = Some(16 * 33 + 12);
    assert!(!banks.program(64, 31, 31, false, 4));
    for line in 31..=34 {
        assert_eq!(banks.table.read(16 * line + 12), 1);
        assert_eq!(banks.bridge.read(0x808 + 4 * line), 0);
    }
    assert_eq!(banks.bridge.read(0x808), 9);
    banks.table.read_only = None;
    assert!(banks.program(64, 31, 31, false, 4));
    assert!(banks.program(64, 36, 36, false, 4));
    assert!(banks.program(64, 45, 5, true, 1));
    for line in [31, 32, 33, 34, 36, 37, 38, 39] {
        assert_eq!(banks.table.read(16 * line), 0xffff_f000);
        assert_eq!(banks.table.read(16 * line + 4), 0xff);
        assert_eq!(
            banks.table.read(16 * line + 8),
            if line < 35 { 31 } else { 36 }
        );
        assert_eq!(banks.table.read(16 * line + 12), 0);
        assert_eq!(banks.bridge.read(0xc08 + 4 * line), 8);
        assert_eq!(banks.bridge.read(0x808 + 4 * line), 1);
    }
    for line in [30, 35, 40] {
        assert_eq!(banks.table.read(16 * line + 12), 1);
    }
    assert_eq!(banks.bridge.read(0x808), 9);
    assert_eq!(banks.bridge.read(0x808 + 4 * 45), 9);
    assert_eq!(banks.table.read(16 * 45 + 8), 5);
    assert_eq!(banks.mip.read(0x20), 0x8000_0021);
    assert_eq!(banks.mip.read(0x30), 0x10);
    assert_eq!(banks.mip.read(0x40), !0x8000_0021);
    assert_eq!(banks.mip.read(0x50), !0x10);
    assert_eq!(banks.mip.read(0x60), 0x8000_0021);
    assert_eq!(banks.mip.read(0x70), 0x10);

    // DWC3 level-triggered event rings enable IACK on every line.
    let level = Banks::new();
    assert!(level.program(64, 31, 31, true, 4));
    for line in 31..35 {
        assert_eq!(level.table.read(16 * line + 8), 31);
        assert_eq!(level.table.read(16 * line + 12), 0);
        assert_eq!(level.bridge.read(0xc08 + 4 * line), 0);
        assert_eq!(level.bridge.read(0x808 + 4 * line), 9);
    }
    assert!(!banks.program(64, 31, 1, false, 1));
    assert!(!banks.program(36, 36, 36, false, 1));
    assert!(!banks.program(64, 1, 64, false, 1));
    banks.bridge.write(8 + 4, 1);
    assert!(!banks.program(64, 1, 1, false, 1));
}
