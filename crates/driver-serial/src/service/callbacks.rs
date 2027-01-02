//! IOSerialFamily slots and blocking loops from drivers/serial/pl011.cpp at f5c9d2c5.
use super::Object;
use super::device::Guard;
use crate::port::{self, Status};
use core::mem::MaybeUninit;
use core::slice;
use pectin_driver_serial_stream::state;

// SAFETY: IOSleep takes a 32-bit millisecond interval on 26B131.
unsafe extern "C" {
    fn kpi_IOSleep(milliseconds: u32);
}

const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
const EXCLUSIVE: i32 = 0xe000_02c5u32 as i32;
const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
const ABORTED: i32 = 0xe000_02ebu32 as i32;

fn result(status: Status) -> i32 {
    match status {
        Status::Success => 0,
        Status::NotOpen => 0xe000_02cdu32 as i32,
        Status::Unsupported => UNSUPPORTED,
        Status::BadArgument => BAD_ARGUMENT,
        Status::Busy => 0xe000_02d5u32 as i32,
        Status::Wait => 0xe000_02bcu32 as i32,
    }
}

pub(super) unsafe extern "C" fn acquire(object: Object, sleep: bool) -> i32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    while *guard.port().0.flags & state::ACQUIRED != 0 {
        if !sleep {
            return EXCLUSIVE;
        }
        if !guard.wait(0) {
            return ABORTED;
        }
    }
    guard.port().0.acquire();
    0
}

pub(super) unsafe extern "C" fn release(object: Object) -> i32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    let (mut port, io) = guard.port();
    port.stop(io);
    guard.wake();
    *guard.port().0.flags = 0;
    0
}

pub(super) unsafe extern "C" fn get(object: Object) -> u32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    let (port, io) = guard.port();
    port.observe(io, 0, 0).flags
}

pub(super) unsafe extern "C" fn set(object: Object, value: u32, mask: u32) -> i32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    let (mut port, io) = guard.port();
    let status = port.set(io, value, mask);
    if matches!(status, Status::Success) {
        guard.wake();
    }
    result(status)
}

pub(super) unsafe extern "C" fn watch(object: Object, value: *mut u32, mask: u32) -> i32 {
    if value.is_null() || mask == 0 {
        return BAD_ARGUMENT;
    }
    // SAFETY: The live receiver and initialized in/out word remain valid
    // for the call. Snapshot the desired bits once, before any wait.
    let mut guard = unsafe { Guard::client(object) };
    // SAFETY: The caller lends the non-null word for this request.
    let desired = unsafe { value.read() };
    loop {
        let (port, io) = guard.port();
        let current = port.observe(io, desired, mask);
        // SAFETY: Publish even on a wait or failure, without retaining a borrow.
        unsafe { value.write(current.flags) };
        if !matches!(current.status, Status::Wait) {
            return result(current.status);
        }
        if !guard.wait(current.drain_ns) {
            return ABORTED;
        }
    }
}

fn execute_event(mut guard: Guard, event: u32, value: u32) -> i32 {
    let (mut port, io) = guard.port();
    let status = port.execute(io, event, value);
    if matches!(status, Status::Success) {
        guard.wake();
    }
    result(status)
}

pub(super) unsafe extern "C" fn execute(object: Object, event: u32, value: u32) -> i32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    execute_event(unsafe { Guard::client(object) }, event, value)
}

pub(super) unsafe extern "C" fn request(object: Object, event: u32, output: *mut u32) -> i32 {
    if output.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    let Some(value) = guard.port().0.request(event) else {
        return UNSUPPORTED;
    };
    // SAFETY: The caller lends one writable word. Leave it alone on errors.
    unsafe { output.write(value) };
    0
}

pub(super) unsafe extern "C" fn send(
    object: Object,
    bytes: *mut u8,
    size: u32,
    done: *mut u32,
    sleep: bool,
) -> i32 {
    if done.is_null() || (size != 0 && bytes.is_null()) {
        return BAD_ARGUMENT;
    }
    // SAFETY: IOSerialFamily lends a live receiver, separate output word
    // and size initialized bytes. A zero-length request never forms a slice.
    let mut guard = unsafe { Guard::client(object) };
    let mut sent = 0;
    // SAFETY: The checked count output is writable throughout this call.
    unsafe { done.write(0) };
    while sent < size {
        let (mut port, io) = guard.port();
        // SAFETY: Only the unaccepted suffix is borrowed for one attempt.
        let input =
            unsafe { slice::from_raw_parts(bytes.add(sent as usize), (size - sent) as usize) };
        let transfer = port.send(io, input);
        match transfer.status {
            Status::Wait if !sleep => break,
            Status::Wait => {
                if !guard.wait(0) {
                    return ABORTED;
                }
            }
            Status::Success => {
                sent += transfer.count;
                // SAFETY: Report each accepted prefix before waking clients.
                unsafe { done.write(sent) };
                guard.wake();
            }
            status => return result(status),
        }
    }
    0
}

pub(super) unsafe extern "C" fn read(
    object: Object,
    bytes: *mut MaybeUninit<u8>,
    size: u32,
    done: *mut u32,
    minimum: u32,
) -> i32 {
    if done.is_null() || (size != 0 && bytes.is_null()) || minimum > size {
        return BAD_ARGUMENT;
    }
    // SAFETY: IOSerialFamily lends the receiver and separate writable data
    // and count outputs. No output bytes are assumed initialized.
    let mut guard = unsafe { Guard::client(object) };
    let mut received = 0;
    // SAFETY: The checked count output is writable throughout this call.
    unsafe { done.write(0) };
    loop {
        let (mut port, io) = guard.port();
        let output = if received == size {
            &mut [][..]
        } else {
            // SAFETY: A wait only occurs below minimum, which fits the
            // buffer. Each attempt borrows just the unwritten suffix.
            unsafe {
                slice::from_raw_parts_mut(bytes.add(received as usize), (size - received) as usize)
            }
        };
        let transfer = port.read(io, output, minimum - received);
        received += transfer.count;
        // SAFETY: Publish progress even on the final attempt or interruption.
        unsafe { done.write(received) };
        if !matches!(transfer.status, Status::Wait) {
            return result(transfer.status);
        }
        if !guard.wait(0) {
            return ABORTED;
        }
    }
}

pub(super) unsafe extern "C" fn next(object: Object) -> u32 {
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    guard.port().0.rx.event()
}

pub(super) unsafe extern "C" fn dequeue(
    object: Object,
    event: *mut u32,
    value: *mut u32,
    sleep: bool,
) -> i32 {
    if event.is_null() || value.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    let mut guard = unsafe { Guard::client(object) };
    loop {
        let (mut port, io) = guard.port();
        let item = port.dequeue(io, sleep);
        match item.status {
            Status::Wait => {
                if !guard.wait(0) {
                    return ABORTED;
                }
            }
            Status::Success => {
                // SAFETY: The caller supplies both writable words.
                unsafe {
                    event.write(item.code);
                    value.write(item.value);
                }
                return 0;
            }
            status => return result(status),
        }
    }
}

pub(super) unsafe extern "C" fn enqueue(
    object: Object,
    event: u32,
    value: u32,
    sleep: bool,
) -> i32 {
    if let Some(milliseconds) = port::delay(event, value, sleep) {
        // SAFETY: Only a sleepable delay enters IOSleep, without the lock.
        unsafe { kpi_IOSleep(milliseconds) };
        return 0;
    }
    // SAFETY: IOSerialFamily supplied the live instance for this slot.
    execute_event(unsafe { Guard::client(object) }, event, value)
}
