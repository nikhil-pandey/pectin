//! SSI register and FIFO cases from tests/drivers/header_test.cpp at 92d42049.

use crate::ssi::{Bus, Rates, Register, StatusCode, divisor, exchange};
use core::cell::{Cell, RefCell};
use core::mem::MaybeUninit;
use std::collections::VecDeque;
use std::vec::Vec;

#[derive(Default)]
struct Ssi {
    config: Cell<u32>,
    active: Cell<u32>,
    selected: Cell<u32>,
    frequency: Cell<u32>,
    wide: bool,
    stuck: bool,
    overflow: bool,
    fifo: RefCell<VecDeque<u32>>,
    chip_select: RefCell<Vec<bool>>,
    ticks: Cell<u32>,
    waits: Cell<u32>,
    last_mask: Cell<u32>,
}

impl Bus for Ssi {
    fn read(&self, reg: Register) -> u32 {
        match reg as u32 {
            0 => self.config.get(),
            0x28 => {
                (u32::from(!self.stuck) << 1) | (u32::from(!self.fifo.borrow().is_empty()) << 3)
            }
            0x34 => u32::from(self.overflow) << 3,
            0x60 => self.fifo.borrow_mut().pop_front().expect("nonempty FIFO"),
            _ => 0,
        }
    }

    fn write(&self, reg: Register, value: u32) {
        match reg as u32 {
            0 => {
                let width = if self.wide { 7 << 16 } else { 7 };
                self.config.set(value & (width | 0xc0));
            }
            8 => self.active.set(value),
            0x10 => self.selected.set(value),
            0x14 => self.frequency.set(value),
            0x60 => {
                let mut fifo = self.fifo.borrow_mut();
                assert!(self.active.get() != 0 && self.selected.get() != 0 && fifo.len() < 4);
                fifo.push_back(value);
            }
            _ => {}
        }
    }

    fn time(&self, delta: u64) -> u64 {
        let now = self.ticks.get().wrapping_add(1);
        self.ticks.set(now);
        u64::from(now.wrapping_add(delta as u32))
    }

    fn wait(&self, mask: u32, _: u64) {
        self.waits.set(self.waits.get() + 1);
        self.last_mask.set(mask);
    }

    fn select(&self, on: bool) {
        self.chip_select.borrow_mut().push(on);
    }
}

fn rates(limit: u32) -> Rates {
    Rates {
        source: 200_000_000,
        requested: limit,
        maximum: limit,
    }
}

#[test]
fn baud_divisor() {
    for (limit, expected) in [(3_000_000, 68), (1, 0)] {
        assert_eq!(divisor(200_000_000, limit), expected);
        let bus = Ssi::default();
        exchange(&bus, rates(limit), 0, 0, &[0], &mut [MaybeUninit::new(0)]);
        assert_eq!(bus.frequency.get(), expected);
    }
}

#[test]
fn modes_frame_widths_timeout_and_overflow() {
    let mut input = [0; 256];
    input[..4].copy_from_slice(&[1, 2, 3, 4]);
    for mode in 0..4 {
        for kind in 0..4 {
            let bus = Ssi {
                wide: kind == 1,
                stuck: kind == 2,
                overflow: kind == 3,
                ..Ssi::default()
            };
            let mut output = [MaybeUninit::new(0); 256];
            let result = exchange(&bus, rates(1_000_000), mode, 1, &input, &mut output);
            let ok = matches!(result.status, StatusCode::Success);
            assert_eq!(ok, kind < 2);
            assert_eq!(bus.active.get(), 0);
            assert_eq!(bus.selected.get(), 0);
            assert_eq!(bus.frequency.get(), 200);
            assert_eq!(*bus.chip_select.borrow(), [true, false]);
            if ok {
                #[allow(unsafe_code, reason = "Read the initialized reply bytes")]
                // SAFETY: Every slot starts initialized and exchange only writes bytes.
                let received = unsafe { output.assume_init_ref() };
                assert_eq!(received, &input);
            }
        }
    }
}

#[test]
fn ready_fifo_needs_no_interrupt_wait() {
    let bus = Ssi::default();
    let mut output = [MaybeUninit::new(0); 4];
    let result = exchange(&bus, rates(1_000_000), 0, 0, &[1, 2, 3, 4], &mut output);
    assert!(matches!(result.status, StatusCode::Success));
    assert_eq!(bus.waits.get(), 0);
    assert_eq!(bus.last_mask.get(), 0);
}
