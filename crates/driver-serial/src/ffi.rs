//! C linkage for native/line.hpp. The driver retains both queues.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use core::mem::{align_of, offset_of, size_of};

use crate::line::{self, Line};
use crate::queue::{self, Cursor, Flow};

#[repr(u32)]
pub enum QueueOp {
    Push,
    Pop,
    Receive,
}

#[repr(C)]
pub struct QueueUpdate {
    first: u32,
    count: u32,
    slot: u32,
    byte: u8,
    store: bool,
    paused: bool,
}

const _: () = {
    assert!(size_of::<Line>() == 20 && align_of::<Line>() == 4);
    assert!(offset_of!(Line, rate) == 0 && offset_of!(Line, bits) == 4);
    assert!(offset_of!(Line, parity) == 8 && offset_of!(Line, stops) == 12);
    assert!(offset_of!(Line, send_break) == 16);
    assert!(size_of::<QueueOp>() == 4 && align_of::<QueueOp>() == 4);
    assert!(QueueOp::Push as u32 == 0 && QueueOp::Pop as u32 == 1 && QueueOp::Receive as u32 == 2);
    assert!(size_of::<Flow>() == 8 && align_of::<Flow>() == 4);
    assert!(offset_of!(Flow, flags) == 0 && offset_of!(Flow, xon) == 4);
    assert!(offset_of!(Flow, xoff) == 5 && offset_of!(Flow, paused) == 6);
    assert!(size_of::<QueueUpdate>() == 16 && align_of::<QueueUpdate>() == 4);
    assert!(offset_of!(QueueUpdate, first) == 0 && offset_of!(QueueUpdate, count) == 4);
    assert!(offset_of!(QueueUpdate, slot) == 8 && offset_of!(QueueUpdate, byte) == 12);
    assert!(offset_of!(QueueUpdate, store) == 13 && offset_of!(QueueUpdate, paused) == 14);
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

// SAFETY: native/line.hpp passes a checked QueueOp and initialized values.
// The live queue storage never crosses the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_queue_update(
    op: QueueOp,
    first: u32,
    count: u32,
    sample: u16,
    mut flow: Flow,
) -> QueueUpdate {
    let mut cursor = Cursor { first, count };
    let mut slot = None;
    let mut byte = 0;
    match op {
        QueueOp::Push => slot = Some(cursor.push()),
        QueueOp::Pop => byte = cursor.pop(sample),
        QueueOp::Receive => slot = flow.receive(&mut cursor, sample as u8),
    }
    QueueUpdate {
        first: cursor.first,
        count: cursor.count,
        slot: slot.unwrap_or_default(),
        byte,
        store: slot.is_some(),
        paused: flow.paused,
    }
}

// SAFETY: The port passes copied IOSerialFamily flags, pause state and TX count.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_transmitting(flags: u32, paused: bool, count: u32) -> bool {
    queue::transmitting(flags, paused, count)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
