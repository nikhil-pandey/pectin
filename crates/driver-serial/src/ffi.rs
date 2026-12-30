//! C linkage for native/line.hpp. The driver retains both queues.
#![allow(
    unsafe_code,
    reason = "C linkage, locked PL011 register access and the kernel panic trap"
)]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::line::Line;
use crate::port::{self, Event, Observation, Port, Reply, Status, Transfer};
use crate::pump;
use crate::queue::{Cursor, Flow, Queue};

#[repr(C)]
struct Locked<'a> {
    port: Port<'a>,
    io: Registers,
}

#[repr(C)]
struct Registers {
    context: *const c_void,
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
}

impl pump::Registers for Registers {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The caller retains the mapped PL011 registers.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: Only the mapped UART configuration, data and interrupt registers are used.
        unsafe { (self.write)(self.context, offset, value) }
    }
}

const _: () = {
    assert!(size_of::<Line>() == 20 && align_of::<Line>() == 4);
    assert!(offset_of!(Line, rate) == 0 && offset_of!(Line, bits) == 4);
    assert!(offset_of!(Line, parity) == 8 && offset_of!(Line, stops) == 12);
    assert!(offset_of!(Line, send_break) == 16);
    assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 4);
    assert!(offset_of!(Cursor, first) == 0 && offset_of!(Cursor, count) == 4);
    assert!(size_of::<Queue>() == 8200 && align_of::<Queue>() == 4);
    assert!(offset_of!(Queue, cursor) == 0 && offset_of!(Queue, bytes) == 8);
    assert!(size_of::<Flow>() == 12 && align_of::<Flow>() == 4);
    assert!(offset_of!(Flow, flags) == 0 && offset_of!(Flow, wired) == 4);
    assert!(offset_of!(Flow, paused) == 5 && offset_of!(Flow, throttled) == 6);
    assert!(offset_of!(Flow, xon) == 7 && offset_of!(Flow, xoff) == 8);
    assert!(offset_of!(Flow, urgent) == 9 && offset_of!(Flow, control_pending) == 10);
    assert!(offset_of!(Flow, awaiting_tx) == 11);
    assert!(size_of::<Port>() == 40 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, line) == 0 && offset_of!(Port, tx) == 8 && offset_of!(Port, rx) == 16);
    assert!(offset_of!(Port, flags) == 24 && offset_of!(Port, flow) == 32);
    assert!(size_of::<Locked>() == 64 && align_of::<Locked>() == 8);
    assert!(offset_of!(Locked, port) == 0 && offset_of!(Locked, io) == 40);
    assert!(size_of::<Status>() == 1 && align_of::<Status>() == 1);
    assert!(
        Status::Success as u8 == 0 && Status::NotOpen as u8 == 1 && Status::Unsupported as u8 == 2
    );
    assert!(Status::BadArgument as u8 == 3 && Status::Busy as u8 == 4 && Status::Wait as u8 == 5);
    assert!(size_of::<Observation>() == 16 && align_of::<Observation>() == 8);
    assert!(
        offset_of!(Observation, drain_ns) == 0
            && offset_of!(Observation, flags) == 8
            && offset_of!(Observation, status) == 12
    );
    assert!(size_of::<Reply>() == 8 && align_of::<Reply>() == 4);
    assert!(offset_of!(Reply, value) == 0 && offset_of!(Reply, supported) == 4);
    assert!(size_of::<Transfer>() == 8 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, count) == 0 && offset_of!(Transfer, status) == 4);
    assert!(size_of::<Event>() == 12 && align_of::<Event>() == 4);
    assert!(
        offset_of!(Event, code) == 0
            && offset_of!(Event, value) == 4
            && offset_of!(Event, status) == 8
    );
    assert!(size_of::<Registers>() == 24 && align_of::<Registers>() == 8);
    assert!(offset_of!(Registers, context) == 0 && offset_of!(Registers, read) == 8);
    assert!(offset_of!(Registers, write) == 16);
};

/// # Safety
/// Hold the native simple lock. Lend initialized, disjoint line, queue, flag and
/// flow fields exclusively. Register callbacks may access only the retained
/// PL011 mapping, without unlocking, unwinding, reentry or retaining references.
// SAFETY: The IRQ checks activation before lending the queues. Publication
// performs the initial unlocked stop entirely in the native driver.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_pump(view: &mut Locked<'_>, tx_interrupt: bool) {
    view.port.pump(&view.io, tx_interrupt);
}

/// # Safety
/// Lend the same locked port as for pump after waiting for ownership.
// SAFETY: The caller has already reacquired the lock and observed a free port.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_acquire(view: &mut Locked<'_>) {
    view.port.acquire();
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: The caller wakes clients only after the queues have been cleared.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_stop(view: &mut Locked<'_>) {
    view.port.stop(&view.io);
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: The native adapter holds the guard throughout the state update.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_set(view: &mut Locked<'_>, value: u32, mask: u32) -> Status {
    view.port.set(&view.io, value, mask)
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: The native adapter copies the results before dropping the lock for a wait.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_observe(
    view: &Locked<'_>,
    desired: u32,
    mask: u32,
) -> Observation {
    view.port.observe(&view.io, desired, mask)
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: Register and queue operations finish before returning to the native guard.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_execute(
    view: &mut Locked<'_>,
    event: u32,
    value: u32,
) -> Status {
    view.port.execute(&view.io, event, value)
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: The driver reads only a locked snapshot of the requested settings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_request(view: &Locked<'_>, event: u32) -> Reply {
    view.port.request(event).into()
}

// SAFETY: This conversion uses only scalar copies before any native sleep.
#[unsafe(no_mangle)]
extern "C" fn pectin_serial_delay(event: u32, value: u32, sleep: bool) -> Reply {
    port::delay(event, value, sleep).into()
}

/// # Safety
/// Lend the same locked port as for pump and a separate, initialized
/// nonempty input range for this attempt.
// SAFETY: The native adapter checks the buffer and advances it by accepted bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_send(
    view: &mut Locked<'_>,
    bytes: *const u8,
    length: u32,
) -> Transfer {
    // SAFETY: The remaining caller buffer covers length bytes. u32 fits isize.
    let input = unsafe { slice::from_raw_parts(bytes, length as usize) };
    view.port.send(&view.io, input)
}

/// # Safety
/// Lend the same locked port as for pump and separate exclusive output
/// for length bytes. The minimum cannot exceed this length.
// SAFETY: The caller validates the buffer and keeps it live until this batch returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_read(
    view: &mut Locked<'_>,
    bytes: *mut MaybeUninit<u8>,
    length: u32,
    minimum: u32,
) -> Transfer {
    let output = if length == 0 {
        &mut [][..]
    } else {
        // SAFETY: The caller provides the remaining writable prefix. No input
        // bytes are assumed initialized and u32 fits isize.
        unsafe { slice::from_raw_parts_mut(bytes, length as usize) }
    };
    view.port.read(&view.io, output, minimum)
}

/// # Safety
/// Lend the initialized receive queue immutably while holding the port lock.
// SAFETY: The port retains the queue for the entire call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_next(rx: &Queue) -> u32 {
    rx.event()
}

/// # Safety
/// Lend the same locked port as for pump.
// SAFETY: A requested wait occurs in the native caller after this borrow ends.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_serial_dequeue(view: &mut Locked<'_>, sleep: bool) -> Event {
    view.port.dequeue(&view.io, sleep)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
