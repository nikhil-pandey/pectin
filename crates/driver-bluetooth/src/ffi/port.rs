//! One locked UART batch at a time. No port reference crosses a sleep,
//! worker wake, registry publication or lock transition.

use crate::port::{self, Channel, Port, Read, Work};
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
}

#[repr(C)]
struct LockedPort<'a> {
    port: Port<'a>,
    io: Effects,
}

const _: () = {
    assert!(size_of::<Channel>() == 1 && align_of::<Channel>() == 1);
    assert!(Channel::Rx as u8 == 0 && Channel::Tx as u8 == 1 && Channel::State as u8 == 2);
    assert!(size_of::<Port>() == 128 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, rx) == 0 && offset_of!(Port, tx) == 32);
    assert!(offset_of!(Port, flags) == 64 && offset_of!(Port, last_rx) == 72);
    assert!(offset_of!(Port, deliver) == 80 && offset_of!(Port, receiver) == 88);
    assert!(offset_of!(Port, sent) == 96 && offset_of!(Port, reports) == 104);
    assert!(offset_of!(Port, packet) == 112 && offset_of!(Port, used) == 120);
    assert!(size_of::<Effects>() == 64 && align_of::<Effects>() == 8);
    assert!(offset_of!(Effects, context) == 0 && offset_of!(Effects, status) == 8);
    assert!(offset_of!(Effects, receive) == 16 && offset_of!(Effects, transmit) == 24);
    assert!(offset_of!(Effects, now) == 32 && offset_of!(Effects, wake) == 40);
    assert!(offset_of!(Effects, account) == 48 && offset_of!(Effects, probe) == 56);
    assert!(size_of::<LockedPort>() == 192 && align_of::<LockedPort>() == 8);
    assert!(offset_of!(LockedPort, port) == 0 && offset_of!(LockedPort, io) == 128);
    assert!(size_of::<Work>() == 2 && align_of::<Work>() == 1);
    assert!(offset_of!(Work, progress) == 0 && offset_of!(Work, interrupts) == 1);
    assert!(size_of::<Read>() == 8 && align_of::<Read>() == 4);
    assert!(offset_of!(Read, count) == 0 && offset_of!(Read, resume) == 4);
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
}

/// # Safety
/// Hold the port lock and lend disjoint, initialized fields and exclusive
/// 16 KiB RX and 8 KiB TX allocations. Each ring has valid cursors with its
/// count initialized bytes starting at head and ending just before tail.
/// Callbacks must not access the lent fields, unlock, reenter or retain them.
// SAFETY: The worker and the receive flush run one synchronous batch.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_pump(
    locked: &mut LockedPort<'_>,
    acquired: bool,
    active: bool,
    bluetool: bool,
    rx_only: bool,
) -> Work {
    locked
        .port
        .pump(&locked.io, acquired && active && !bluetool, rx_only)
}

/// # Safety
/// Lend the same locked port and initialized ranges as for pump.
// SAFETY: Release and flush retain the lock until discard has finished.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_discard(locked: &mut LockedPort<'_>, rx: bool, tx: bool) {
    locked.port.discard(&locked.io, rx, tx);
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
) -> u32 {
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
    event: bool,
) -> Read {
    // SAFETY: The caller verified this allocation. Only the returned
    // prefix is initialized by the operation.
    let data = unsafe { slice::from_raw_parts_mut(output, length as usize) };
    locked.port.dequeue(data, event)
}
