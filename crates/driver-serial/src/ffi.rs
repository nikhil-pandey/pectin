//! C linkage for native/line.hpp. The driver retains both queues.
#![allow(
    unsafe_code,
    reason = "C linkage, locked PL011 register access and the kernel panic trap"
)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::line::{self, Line};
use crate::pump;
use crate::queue::{Cursor, Flow, Queue};

#[repr(u32)]
pub enum QueueOp {
    Push,
    Pop,
}

#[repr(C)]
struct Registers {
    context: *const c_void,
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
}

impl pump::Registers for Registers {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The caller retains the mapped PL011 data and flag registers.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: Only the mapped data, error clear and mask registers are used.
        unsafe { (self.write)(self.context, offset, value) }
    }
}

const _: () = {
    assert!(size_of::<Line>() == 20 && align_of::<Line>() == 4);
    assert!(offset_of!(Line, rate) == 0 && offset_of!(Line, bits) == 4);
    assert!(offset_of!(Line, parity) == 8 && offset_of!(Line, stops) == 12);
    assert!(offset_of!(Line, send_break) == 16);
    assert!(size_of::<QueueOp>() == 4 && align_of::<QueueOp>() == 4);
    assert!(QueueOp::Push as u32 == 0 && QueueOp::Pop as u32 == 1);
    assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 4);
    assert!(offset_of!(Cursor, first) == 0 && offset_of!(Cursor, count) == 4);
    assert!(size_of::<Queue>() == 8200 && align_of::<Queue>() == 4);
    assert!(offset_of!(Queue, cursor) == 0 && offset_of!(Queue, bytes) == 8);
    assert!(size_of::<Flow>() == 12 && align_of::<Flow>() == 4);
    assert!(offset_of!(Flow, flags) == 0 && offset_of!(Flow, xon) == 4);
    assert!(offset_of!(Flow, xoff) == 5 && offset_of!(Flow, paused) == 6);
    assert!(offset_of!(Flow, throttled) == 7 && offset_of!(Flow, urgent) == 8);
    assert!(offset_of!(Flow, control_pending) == 9 && offset_of!(Flow, awaiting_tx) == 10);
    assert!(size_of::<Registers>() == 24 && align_of::<Registers>() == 8);
    assert!(offset_of!(Registers, context) == 0 && offset_of!(Registers, read) == 8);
    assert!(offset_of!(Registers, write) == 16);
};

// SAFETY: The driver passes an initialized copy of the checked Line layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_divisor(line: Line) -> u32 {
    line.divisor()
}

// SAFETY: Same native Line layout and by-value transfer as divisor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_valid(line: Line) -> bool {
    line.valid()
}

// SAFETY: Same native Line layout and by-value transfer as divisor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_format(line: Line) -> u32 {
    line.format()
}

// SAFETY: The native queue passes a single copied PL011 sample.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_receive_event(sample: u32) -> u32 {
    line::receive_event(sample)
}

// SAFETY: Only the two scalar queue dimensions cross the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_queue_flags(count: u32, capacity: u32) -> u32 {
    line::queue_flags(count, capacity)
}

/// # Safety
/// Lend an initialized queue exclusively. Push only when there is space
/// and pop only when a sample is available.
// SAFETY: The port holds the simple lock. Host queue fixtures are single-threaded.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_queue_update(queue: &mut Queue, op: QueueOp, sample: u16) -> u8 {
    match op {
        QueueOp::Push => {
            queue.push(sample);
            0
        }
        QueueOp::Pop => queue.pop(),
    }
}

/// # Safety
/// Hold the active port's simple lock and lend two disjoint, initialized
/// queues and the exclusive flow snapshot. Register callbacks may only
/// access the mapped UART and must not re-enter or retain the borrows.
// SAFETY: Port::pump lends the queues only after activation. The register
// context points at the separate MmioRegion member of the same stable port.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_pump(
    registers: &Registers,
    tx: &mut Queue,
    rx: &mut Queue,
    flow: &mut Flow,
    flags: u32,
    wired: bool,
    tx_interrupt: bool,
) {
    pump::service(registers, tx, rx, flow, flags, wired, tx_interrupt);
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
