//! IOSerialFamily methods installed directly in the UARTA service vtable.
use super::uart::{Service, Uart};
use crate::port::Effects;
use crate::session::{Session, Status};
use crate::worker::{self, ABORTED, BAD_ARGUMENT, Device, Locked, NOT_OPEN, SUCCESS, Wait};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::slice;
use pectin_driver_serial_stream::event;

const _: () = {
    assert!(size_of::<Session>() == 28 && align_of::<Session>() == 4);
    assert!(offset_of!(Session, baud) == 0 && offset_of!(Session, bits) == 4);
    assert!(offset_of!(Session, parity) == 8 && offset_of!(Session, stops) == 12);
    assert!(offset_of!(Session, flow) == 16 && offset_of!(Session, latency) == 20);
    assert!(offset_of!(Session, xon) == 24 && offset_of!(Session, xoff) == 25);
    assert!(offset_of!(Session, acquired) == 26 && offset_of!(Session, active) == 27);
};

// SAFETY: The driver lends its zeroed session before service publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_initialize(session: &mut Session) -> u32 {
    session.initialize()
}

// SAFETY: IOCreateThread receives the permanent service after IRQ setup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_worker(context: *mut c_void) {
    // SAFETY: This worker owns the sole UARTA pump for the entire boot.
    let io = unsafe { Uart::new(context.cast()) };
    let mut last_io = io.now();
    while worker::step(&io, &mut last_io) {}
}

// SAFETY: The serial vtable supplies its initialized service and sleep flag.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_acquire(service: *mut Service, sleep: bool) -> i32 {
    // SAFETY: All fields were installed before publication. The process
    // name is a local terminated copy, and the log reads a single flag.
    unsafe {
        let io = Uart::new(service);
        let mut name = [0; 32];
        let status = worker::acquire(&io, sleep, &mut name);
        if status != SUCCESS {
            return status;
        }
        let client = if name[0] == 0 {
            c"?".as_ptr()
        } else {
            name.as_ptr().cast::<c_char>()
        };
        log!(
            c"[pectin:bluetooth] acquirePort by '%s' (bluetool_shim=%u)\n",
            client,
            u32::from(io.bluetool())
        );
    }
    SUCCESS
}

// SAFETY: The serial vtable supplies its initialized service.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_release(service: *mut Service) -> i32 {
    // SAFETY: Service and counters remain live after releasing the lock.
    unsafe {
        let io = Uart::new(service);
        let status = worker::release(&io);
        if status == SUCCESS {
            let (tx, rx) = io.totals();
            log!(
                c"[pectin:bluetooth] releasePort (tx=%llu rx=%llu)\n",
                tx,
                rx
            );
        }
        status
    }
}

// SAFETY: The serial vtable supplies the service and two state masks.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_set_state(
    service: *mut Service,
    state: u32,
    mask: u32,
) -> i32 {
    // SAFETY: The published service and its locks remain live.
    let io = unsafe { Uart::new(service) };
    if io.lock().with_port(|port| port.set(&io, state, mask)) {
        SUCCESS
    } else {
        NOT_OPEN
    }
}

// SAFETY: The serial vtable supplies the initialized service.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_get_state(service: *mut Service) -> u32 {
    // SAFETY: The published service and its locks remain live.
    let io = unsafe { Uart::new(service) };
    io.lock().with_port(|port| *port.flags)
}

// SAFETY: XNU lends an optional initialized, exclusively writable state word.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_watch(
    service: *mut Service,
    state: Option<&mut u32>,
    mask: u32,
) -> i32 {
    let Some(state) = state else {
        return BAD_ARGUMENT;
    };
    let desired = *state;
    // SAFETY: The service remains live throughout the wait.
    let io = unsafe { Uart::new(service) };
    let mut guard = io.lock();
    loop {
        let status = guard.with_port(|p| p.session.watch(*p.flags, desired, mask));
        if !matches!(status, Status::Wait) {
            *state = guard.with_port(|p| *p.flags);
            return if matches!(status, Status::Ready) {
                SUCCESS
            } else {
                NOT_OPEN
            };
        }
        if guard.interrupted(Wait::State) {
            *state = guard.with_port(|p| *p.flags);
            return ABORTED;
        }
    }
}

// SAFETY: The serial vtable supplies the initialized service.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_next(service: *mut Service) -> u32 {
    // SAFETY: The published service and its locks remain live.
    let io = unsafe { Uart::new(service) };
    io.lock().with_port(|p| p.session.next(p.rx.count()))
}

// SAFETY: Both event arguments are scalars provided by IOSerialFamily.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_execute(service: *mut Service, event: u32, data: u32) -> i32 {
    // SAFETY: The published service and its locks remain live.
    worker::execute(&unsafe { Uart::new(service) }, event, data)
}

// SAFETY: IOSerialFamily passes a null or writable event result.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_request(
    service: *mut Service,
    event: u32,
    data: *mut u32,
) -> i32 {
    if data.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: XNU lends the result exclusively for this call.
    let io = unsafe { Uart::new(service) };
    io.lock().with_port(|p| {
        // SAFETY: The non-null output is writable and disjoint from the queues.
        unsafe { data.write(p.session.request(event, p.rx.count(), p.tx.count())) };
    });
    SUCCESS
}

// SAFETY: Queued events share the immediate event path, including its lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_enqueue_event(
    service: *mut Service,
    event: u32,
    data: u32,
    _: bool,
) -> i32 {
    // SAFETY: The serial vtable supplies the initialized service.
    worker::execute(&unsafe { Uart::new(service) }, event, data)
}

// SAFETY: IOSerialFamily supplies optional writable event and byte outputs.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_dequeue_event(
    service: *mut Service,
    kind: *mut u32,
    data: *mut u32,
    sleep: bool,
) -> i32 {
    if kind.is_null() || data.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The published service remains live while sleeping.
    let io = unsafe { Uart::new(service) };
    let mut guard = io.lock();
    let status = loop {
        let mut byte = [MaybeUninit::new(0u8)];
        let result = guard.with_port(|port| port.dequeue(&mut byte, 1, true));
        if matches!(result.status, Status::Ready) {
            // SAFETY: The single-byte destination is initialized, and both
            // event outputs are valid until this method returns.
            unsafe {
                kind.write(event::VALID_DATA_BYTE);
                data.write(byte[0].assume_init().into());
            }
            if result.resume {
                io.wake_worker();
            }
            return SUCCESS;
        }
        if matches!(result.status, Status::Closed) {
            break NOT_OPEN;
        }
        if !sleep {
            break SUCCESS;
        }
        if guard.interrupted(Wait::Rx) {
            break ABORTED;
        }
    };
    // SAFETY: A closed, empty or interrupted read fills both outputs.
    unsafe {
        kind.write(event::END_OF_QUEUE);
        data.write(0);
    }
    status
}

// SAFETY: IOSerialFamily lends the immutable input and disjoint count
// through the last possible wait. Neither is part of the UART state.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_enqueue(
    service: *mut Service,
    bytes: *const u8,
    size: u32,
    count: *mut u32,
    sleep: bool,
) -> i32 {
    if count.is_null() || (size != 0 && bytes.is_null()) {
        return BAD_ARGUMENT;
    }
    // SAFETY: A nonempty input is readable for size bytes. Initialize
    // the possibly uninitialized count before borrowing it as a u32.
    unsafe {
        count.write(0);
        if size == 0 {
            return SUCCESS;
        }
        let input = slice::from_raw_parts(bytes, size as usize);
        worker::enqueue(&Uart::new(service), input, &mut *count, sleep)
    }
}

// SAFETY: IOSerialFamily lends the separate buffer and count exclusively
// until the method returns. The caller consumes only the initialized prefix.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_dequeue(
    service: *mut Service,
    bytes: *mut MaybeUninit<u8>,
    size: u32,
    count: *mut u32,
    minimum: u32,
) -> i32 {
    if count.is_null() || (size != 0 && bytes.is_null()) {
        return BAD_ARGUMENT;
    }
    // SAFETY: The writable allocation covers size bytes. The caller
    // guarantees it remains live across the intervening waits.
    unsafe {
        count.write(0);
        if size == 0 {
            return SUCCESS;
        }
        let output = slice::from_raw_parts_mut(bytes, size as usize);
        worker::dequeue(&Uart::new(service), output, &mut *count, minimum)
    }
}
