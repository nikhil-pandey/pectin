//! One locked UART batch at a time. No port reference crosses a sleep,
//! worker wake, registry publication or lock transition.

use crate::port::{self, Channel, Port, Schedule, Transfer, Work};
use crate::session::{Action, Session, Status};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::slice;

type Context = *mut c_void;

#[repr(C)]
struct Effects {
    context: Context,
    status: unsafe extern "C" fn(Context) -> u32,
    receive: unsafe extern "C" fn(Context) -> u8,
    transmit: unsafe extern "C" fn(Context, u8),
    now: extern "C" fn() -> u64,
    wake: unsafe extern "C" fn(Context, Channel),
    account: unsafe extern "C" fn(Context, bool),
    probe: extern "C" fn(u16),
    select_client: unsafe extern "C" fn(Context, bool),
}

#[repr(C)]
struct LockedPort<'a> {
    port: Port<'a>,
    io: Effects,
}

const _: () = {
    assert!(size_of::<Channel>() == 1 && align_of::<Channel>() == 1);
    assert!(Channel::Rx as u8 == 0 && Channel::Tx as u8 == 1 && Channel::State as u8 == 2);
    assert!(size_of::<Port>() == 136 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, rx) == 0 && offset_of!(Port, tx) == 32);
    assert!(offset_of!(Port, flags) == 64 && offset_of!(Port, last_rx) == 72);
    assert!(offset_of!(Port, deliver) == 80 && offset_of!(Port, receiver) == 88);
    assert!(offset_of!(Port, sent) == 96 && offset_of!(Port, reports) == 104);
    assert!(offset_of!(Port, packet) == 112 && offset_of!(Port, used) == 120);
    assert!(offset_of!(Port, session) == 128);
    assert!(size_of::<Effects>() == 72 && align_of::<Effects>() == 8);
    assert!(offset_of!(Effects, context) == 0 && offset_of!(Effects, status) == 8);
    assert!(offset_of!(Effects, receive) == 16 && offset_of!(Effects, transmit) == 24);
    assert!(offset_of!(Effects, now) == 32 && offset_of!(Effects, wake) == 40);
    assert!(offset_of!(Effects, account) == 48 && offset_of!(Effects, probe) == 56);
    assert!(offset_of!(Effects, select_client) == 64);
    assert!(size_of::<LockedPort>() == 208 && align_of::<LockedPort>() == 8);
    assert!(offset_of!(LockedPort, port) == 0 && offset_of!(LockedPort, io) == 136);
    assert!(size_of::<Session>() == 28 && align_of::<Session>() == 4);
    assert!(offset_of!(Session, baud) == 0 && offset_of!(Session, bits) == 4);
    assert!(offset_of!(Session, parity) == 8 && offset_of!(Session, stops) == 12);
    assert!(offset_of!(Session, flow) == 16 && offset_of!(Session, latency) == 20);
    assert!(offset_of!(Session, xon) == 24 && offset_of!(Session, xoff) == 25);
    assert!(offset_of!(Session, acquired) == 26 && offset_of!(Session, active) == 27);
    assert!(size_of::<Schedule>() == 1 && align_of::<Schedule>() == 1);
    assert!(
        Schedule::Progress as u8 == 0
            && Schedule::Interrupt as u8 == 1
            && Schedule::Poll as u8 == 2
    );
    assert!(size_of::<Status>() == 1 && align_of::<Status>() == 1);
    assert!(Status::Ready as u8 == 0 && Status::Closed as u8 == 1 && Status::Wait as u8 == 2);
    assert!(size_of::<Action>() == 1 && align_of::<Action>() == 1);
    assert!(Action::Done as u8 == 0 && Action::Closed as u8 == 1 && Action::WakeWorker as u8 == 2);
    assert!(size_of::<Work>() == 16 && align_of::<Work>() == 8);
    assert!(offset_of!(Work, sleep_ns) == 0 && offset_of!(Work, schedule) == 8);
    assert!(offset_of!(Work, interrupts) == 9 && offset_of!(Work, ready) == 10);
    assert!(size_of::<Transfer>() == 8 && align_of::<Transfer>() == 4);
    assert!(
        offset_of!(Transfer, count) == 0
            && offset_of!(Transfer, status) == 4
            && offset_of!(Transfer, resume) == 5
    );
};

impl port::Effects for Effects {
    fn status(&self) -> u32 {
        // SAFETY: The service retains the live UART status register.
        unsafe { (self.status)(self.context) }
    }

    fn receive(&self) -> u8 {
        // SAFETY: The native owner reads one byte from the ready UART.
        unsafe { (self.receive)(self.context) }
    }

    fn transmit(&self, byte: u8) {
        // SAFETY: The UART has room and its mapping remains live.
        unsafe { (self.transmit)(self.context, byte) }
    }

    fn now(&self) -> u64 {
        (self.now)()
    }

    fn wake(&self, channel: Channel) {
        // SAFETY: These channels use the held port lock without dropping it.
        unsafe { (self.wake)(self.context, channel) }
    }

    fn account(&self, tx: bool) {
        // SAFETY: Only the separate native diagnostic totals are touched.
        unsafe { (self.account)(self.context, tx) }
    }

    fn probe(&self, opcode: u16) {
        (self.probe)(opcode)
    }

    fn select_client(&self, bluetool: bool) {
        // SAFETY: Only the separate native BlueTool diagnostic flag changes.
        unsafe { (self.select_client)(self.context, bluetool) }
    }
}

/// # Safety
/// Hold the port lock and lend disjoint, initialized fields and exclusive
/// 16 KiB RX and 8 KiB TX allocations. Each ring has valid cursors with its
/// count initialized bytes starting at head and ending just before tail.
/// Callbacks must not access the lent fields, unlock, reenter or retain them.
/// Supply the worker's separate initialized uptime slot exclusively.
// SAFETY: The worker runs a single synchronous batch before publishing or sleeping.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_pump(
    locked: &mut LockedPort<'_>,
    bluetool: bool,
    irq: bool,
    last_io: &mut u64,
) -> Work {
    locked.port.service(&locked.io, bluetool, irq, last_io)
}

/// # Safety
/// Supply the zeroed session exclusively before publishing the service.
// SAFETY: The driver still owns the initialized port storage at registration.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_initialize(session: &mut Session) -> u32 {
    session.initialize()
}

/// # Safety
/// Lend the same locked port as for pump and a separate 32-byte process name.
// SAFETY: The native owner zeros this buffer before asking XNU for the name.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_acquire(locked: &mut LockedPort<'_>, process: &[u8; 32]) {
    locked.port.acquire(&locked.io, process)
}

/// # Safety
/// Lend the same locked port and initialized ranges as for pump.
// SAFETY: Release ends the borrow before waking the worker and next acquirer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_release(locked: &mut LockedPort<'_>) -> bool {
    locked.port.release(&locked.io)
}

/// # Safety
/// Lend the same locked port and initialized ranges as for pump.
// SAFETY: The driver keeps the lock while setting state and notifying watchers.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_set_state(
    locked: &mut LockedPort<'_>,
    value: u32,
    mask: u32,
) -> bool {
    locked.port.set(&locked.io, value, mask)
}

/// # Safety
/// Lend the initialized session immutably under the port lock.
// SAFETY: The caller ends this borrow before each possible wait.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_watch(
    session: &Session,
    flags: u32,
    desired: u32,
    mask: u32,
) -> Status {
    session.watch(flags, desired, mask)
}

/// # Safety
/// Lend the initialized session immutably under the port lock.
// SAFETY: The caller reads the queue count under the same lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_next(session: &Session, received: u32) -> u32 {
    session.next(received)
}

/// # Safety
/// Lend the same locked port and initialized ranges as for pump.
// SAFETY: Any worker wake follows this synchronous event operation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_execute(
    locked: &mut LockedPort<'_>,
    event: u32,
    data: u32,
    bluetool: bool,
) -> Action {
    locked.port.execute(&locked.io, event, data, bluetool)
}

/// # Safety
/// Lend the initialized session immutably under the port lock.
// SAFETY: The caller copies both queue counts under the same lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_request(
    session: &Session,
    event: u32,
    rx: u32,
    tx: u32,
) -> u32 {
    session.request(event, rx, tx)
}

/// # Safety
/// Lend the port as for pump and a disjoint immutable input of length bytes.
// SAFETY: The native adapter lends only the remaining caller input and
// always ends this borrow before waiting for space.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_enqueue(
    locked: &mut LockedPort<'_>,
    input: *const u8,
    length: u32,
    bluetool: bool,
) -> Transfer {
    // SAFETY: The caller verified a nonempty buffer. u32 fits in isize.
    let data = unsafe { slice::from_raw_parts(input, length as usize) };
    locked.port.enqueue(&locked.io, data, bluetool)
}

/// # Safety
/// Lend the port as for pump and separate, exclusive writable output for
/// length bytes. An event pops one available byte with length set to one.
// SAFETY: The serial adapter remains locked until the result is consumed.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_dequeue(
    locked: &mut LockedPort<'_>,
    output: *mut MaybeUninit<u8>,
    length: u32,
    minimum: u32,
    event: bool,
) -> Transfer {
    // SAFETY: The caller verified this allocation. Only the returned
    // prefix is initialized by the operation.
    let data = unsafe { slice::from_raw_parts_mut(output, length as usize) };
    locked.port.dequeue(data, minimum, event)
}
