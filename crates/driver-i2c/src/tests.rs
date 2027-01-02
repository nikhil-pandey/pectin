//! DesignWare wire model and command checks from tests/drivers/header_test.cpp at 92d42049.

use crate::transaction::{Bus, Register, Result, transfer};
use core::cell::{Cell, RefCell};
use core::mem::MaybeUninit;
use std::vec::Vec;

#[derive(Default)]
struct Wire {
    abort: bool,
    stuck: Cell<bool>,
    active: Cell<u32>,
    pending: Cell<u32>,
    commands: RefCell<Vec<u32>>,
    ticks: Cell<u32>,
    wake: bool,
    waits: Cell<u32>,
    last_mask: Cell<u32>,
}

// Use the DesignWare register addresses and bits independently of the transfer logic.
impl Bus for Wire {
    fn read(&self, reg: Register) -> u32 {
        match reg as u32 {
            0x6c | 0x9c => self.active.get(),
            0x70 => (u32::from(!self.stuck.get()) << 1) | (u32::from(self.pending.get() != 0) << 3),
            0x80 => u32::from(self.abort),
            0x34 if self.abort => 1 << 6,
            0x34 => self.commands.borrow().last().copied().unwrap_or(0) & 0x200,
            0x10 => {
                assert_eq!(self.pending.replace(0), 1);
                44
            }
            _ => 0,
        }
    }

    fn write(&self, reg: Register, value: u32) {
        match reg as u32 {
            0x6c => self.active.set(value & 1),
            0x10 => {
                self.commands.borrow_mut().push(value);
                if value & 0x100 != 0 {
                    self.pending.set(self.pending.get() + 1);
                }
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
        if self.wake {
            self.waits.set(self.waits.get() + 1);
            self.last_mask.set(mask);
            self.stuck.set(false);
        }
    }
}

#[test]
fn repeated_start_read_write_abort_and_timeout() {
    for (kind, expected) in [
        Result::Success,
        Result::Success,
        Result::Success,
        Result::NoDevice,
        Result::Failed,
    ]
    .into_iter()
    .enumerate()
    {
        let wire = Wire {
            abort: kind == 3,
            stuck: Cell::new(kind == 4),
            ..Wire::default()
        };
        let writes = if kind == 1 { 0 } else { 2 };
        let reads = if kind == 2 { 0 } else { 2 };
        let mut output = [MaybeUninit::new(0); 2];
        let result = transfer(
            &wire,
            200_000_000,
            100_000,
            0x44,
            &[1, 2][..writes],
            &mut output[..reads],
        );
        assert!(result.status == expected);
        assert_eq!(wire.active.get(), 0);
        let commands = wire.commands.borrow();
        match kind {
            0 => {
                assert_eq!(*commands, [1, 2, 0x500, 0x300]);
                #[allow(unsafe_code, reason = "Read the initialized reply byte")]
                // SAFETY: Each slot starts initialized and transfer only writes bytes.
                let second = unsafe { output[1].assume_init() };
                assert_eq!(second, 44);
            }
            1 => assert_eq!(*commands, [0x100, 0x300]),
            2 => assert_eq!(*commands, [1, 0x202]),
            _ => {}
        }
    }
}

#[test]
fn interrupt_wait_wakes_transfer() {
    let wire = Wire {
        stuck: Cell::new(true),
        wake: true,
        ..Wire::default()
    };
    let result = transfer(
        &wire,
        200_000_000,
        100_000,
        0x44,
        &[1],
        &mut [MaybeUninit::new(0)],
    );
    assert!(result.status == Result::Success);
    assert_eq!(wire.waits.get(), 1);
    let required = (1 << 4) | (1 << 9) | (1 << 6); // TX empty, STOP detected, TX abort.
    assert_eq!(wire.last_mask.get() & required, required);
}
