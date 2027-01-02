//! Script one synchronous IOKit call at a time. The native SDK values and
//! wire layouts are checked independently in tests/hevc/kern_layout.c.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    reason = "Match IOKit identifiers"
)]
#![allow(
    unsafe_code,
    reason = "Check the native client's borrowed input and result slots"
)]

use super::{BUFFER, CONNECTION, REQUEST_BYTES, SERIAL, SERVICE, SESSION};
use core::ffi::{CStr, c_char, c_void};
use core::slice;
use std::sync::{LazyLock, Mutex};

pub(crate) static mach_task_self_: u32 = 812;
static MATCHING: u8 = 0;

#[derive(Default)]
pub(crate) struct Reply {
    pub status: i32,
    pub service: u32,
    pub connection: u32,
    pub caps: [u32; 8],
    pub caps_bytes: usize,
    pub handle: u64,
    pub address: u64,
    pub mapped: u64,
    pub map_status: i32,
    pub message: Vec<u8>,
    pub output: [u64; 2],
    pub count: u32,
    pub timeout: u32,
}

static REPLY: LazyLock<Mutex<Reply>> = LazyLock::new(Mutex::default);
static CALLS: Mutex<Vec<&str>> = Mutex::new(Vec::new());

pub(crate) fn script(reply: Reply) {
    *REPLY.lock().unwrap() = reply;
}

pub(crate) fn status(status: i32) {
    REPLY.lock().unwrap().status = status;
}

fn record(call: &'static str) {
    CALLS.lock().unwrap().push(call);
}

#[track_caller]
pub(crate) fn check_calls(expected: &[&str]) {
    let mut calls = CALLS.lock().unwrap();
    assert_eq!(*calls, expected);
    calls.clear();
}

pub(crate) unsafe fn IOServiceMatching(name: *const c_char) -> *mut c_void {
    // SAFETY: connect supplies a static C string.
    assert_eq!(unsafe { CStr::from_ptr(name) }, c"PectinV3DAccelerator");
    record("match");
    (&raw const MATCHING).cast_mut().cast()
}

pub(crate) unsafe fn IOServiceGetMatchingService(port: u32, dict: *mut c_void) -> u32 {
    assert_eq!(port, 0);
    assert_eq!(dict, (&raw const MATCHING).cast_mut().cast());
    record("lookup");
    REPLY.lock().unwrap().service
}

pub(crate) unsafe fn IOServiceOpen(service: u32, task: u32, kind: u32, conn: &mut u32) -> i32 {
    assert_eq!(
        (service, task, kind, *conn),
        (SERVICE, mach_task_self_, 0, 0)
    );
    record("open");
    let reply = REPLY.lock().unwrap();
    *conn = reply.connection;
    reply.status
}

pub(crate) unsafe fn IOObjectRelease(service: u32) -> i32 {
    assert_eq!(service, SERVICE);
    record("release");
    0
}

pub(crate) unsafe fn IOServiceClose(conn: u32) -> i32 {
    assert_eq!(conn, CONNECTION);
    record("disconnect");
    REPLY.lock().unwrap().status
}

pub(crate) unsafe fn IOConnectCallStructMethod(
    conn: u32,
    selector: u32,
    input: *const c_void,
    size: usize,
    out: *mut c_void,
    bytes: &mut usize,
) -> i32 {
    assert_eq!((conn, selector, size, *bytes), (CONNECTION, 32, 0, 32));
    assert!(input.is_null());
    let reply = REPLY.lock().unwrap();
    assert!(reply.caps_bytes <= *bytes);
    // SAFETY: QUERY supplies an exclusive initialized Caps, exactly eight
    // contiguous u32 fields. The script only replaces the reported prefix.
    let dst = unsafe { slice::from_raw_parts_mut(out.cast::<u8>(), *bytes) };
    assert_eq!(dst, [0; 32]);
    record("query");
    *bytes = reply.caps_bytes;
    let caps = reply.caps.map(u32::to_le_bytes);
    dst[..*bytes].copy_from_slice(&caps.as_flattened()[..*bytes]);
    reply.status
}

#[allow(
    clippy::too_many_arguments,
    reason = "IOConnectCallMethod with both output forms"
)]
pub(crate) unsafe fn IOConnectCallMethod(
    conn: u32,
    selector: u32,
    input: *const u64,
    inputs: u32,
    message: *const c_void,
    bytes: usize,
    out: *mut u64,
    count: &mut u32,
    reply: *mut c_void,
    capacity: *mut usize,
) -> i32 {
    assert_eq!((conn, inputs, *count), (CONNECTION, 0, 1));
    assert!(input.is_null() && reply.is_null() && capacity.is_null());
    let reply = REPLY.lock().unwrap();
    assert_eq!(bytes, reply.message.len());
    // SAFETY: OPEN and SUBMIT supply a complete fixed descriptor or a packed
    // job followed by the checked number of FIFO bytes and a separate output.
    unsafe {
        assert_eq!(
            slice::from_raw_parts(message.cast::<u8>(), bytes),
            reply.message
        );
        out.write(reply.output[0]);
    }
    record(match selector {
        33 => "session",
        34 => "submit",
        _ => panic!("unexpected selector {selector}"),
    });
    *count = reply.count;
    reply.status
}

pub(crate) unsafe fn IOConnectCallScalarMethod(
    conn: u32,
    selector: u32,
    input: *const u64,
    inputs: u32,
    out: *mut u64,
    count: *mut u32,
) -> i32 {
    assert_eq!(conn, CONNECTION);
    let reply = REPLY.lock().unwrap();
    // SAFETY: The client passes a complete initialized stack input array.
    let args = unsafe { slice::from_raw_parts(input, inputs as usize) };
    match selector {
        35 => {
            assert_eq!(args, [u64::from(SESSION), SERIAL, u64::from(reply.timeout)]);
            // SAFETY: WAIT lends a count and two separate initialized output slots.
            unsafe {
                assert_eq!(*count, 2);
                let outputs = slice::from_raw_parts_mut(out, 2);
                assert_eq!(outputs, [0, 0]);
                outputs.copy_from_slice(&reply.output);
                *count = reply.count;
            }
            record("wait");
        }
        2 => {
            assert_eq!(args, [REQUEST_BYTES as u64]);
            // SAFETY: CREATE_BO lends three initialized output slots and their count.
            unsafe {
                assert_eq!(*count, 3);
                let outputs = slice::from_raw_parts_mut(out, 3);
                assert_eq!(outputs, [0, 0, 0]);
                outputs.copy_from_slice(&[reply.handle, 1234, 5678]);
            }
            record("create");
        }
        36 | 3 | 7 => {
            assert!(out.is_null() && count.is_null());
            if selector == 36 {
                assert_eq!(args, [u64::from(SESSION)]);
                record("close");
            } else {
                assert_eq!(args, [u64::from(BUFFER)]);
                record(if selector == 3 { "free" } else { "sync" });
            }
        }
        _ => panic!("unexpected selector {selector}"),
    }
    reply.status
}

pub(crate) unsafe fn IOConnectMapMemory64(
    conn: u32,
    handle: u32,
    task: u32,
    address: &mut u64,
    size: &mut u64,
    options: u32,
) -> i32 {
    assert_eq!((conn, handle, task), (CONNECTION, BUFFER, mach_task_self_));
    assert_eq!((options, *address, *size), (0x301, 0, 0));
    record("map");
    let reply = REPLY.lock().unwrap();
    *address = reply.address;
    *size = reply.mapped;
    reply.map_status
}

pub(crate) unsafe fn IOConnectUnmapMemory64(
    conn: u32,
    handle: u32,
    task: u32,
    address: u64,
) -> i32 {
    assert_eq!((conn, handle, task), (CONNECTION, BUFFER, mach_task_self_));
    let reply = REPLY.lock().unwrap();
    assert_eq!(address, reply.address);
    record("unmap");
    reply.status
}
