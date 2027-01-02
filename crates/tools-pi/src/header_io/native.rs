//! Synchronous IOKit user-client calls for the expansion header.
#![allow(
    unsafe_code,
    reason = "Darwin Mach ports, user-client buffers and libc"
)]

use crate::iokit::Service;
use crate::probe::{Reply, Request};
use std::ffi::{CStr, c_char, c_void};

// SAFETY: mach_init.h defines mach_task_self() as a 32-bit port. IOKitLib.h
// uses 32-bit selectors, status and handles, and size_t for buffer lengths.
// The remaining calls use the unsigned argument and result types in unistd.h.
unsafe extern "C" {
    static mut mach_task_self_: u32;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connection: &mut u32) -> i32;
    fn IOConnectCallStructMethod(
        connection: u32,
        method: u32,
        input: &Request,
        size: usize,
        output: &mut Reply,
        capacity: &mut usize,
    ) -> i32;
    fn IOServiceClose(connection: u32) -> i32;
    fn alarm(seconds: u32) -> u32;
    fn usleep(microseconds: u32) -> i32;
    fn geteuid() -> u32;
}

pub(super) fn start_alarm() {
    // SAFETY: The standalone probe owns the process alarm.
    unsafe { alarm(12) };
}

pub(super) fn settle() {
    // SAFETY: A one-millisecond settling delay requires no borrowed state.
    unsafe { usleep(1000) };
}

pub(super) fn user_id() -> u32 {
    // SAFETY: The process identity query takes no arguments.
    unsafe { geteuid() }
}

pub(super) struct Controller(u32);

impl Controller {
    pub fn open(class: &CStr) -> Self {
        // SAFETY: The name outlives matching. Transfer the dictionary once.
        let service = unsafe { Service::matching(IOServiceMatching(class.as_ptr())) };
        check!(service.is_some());
        let service = service.unwrap();
        let parent = service.parent();
        check!(parent.is_some());
        let parent = parent.unwrap();
        check!(parent.conforms(c"PectinRP1"));
        drop(parent);
        let mut port = 0;
        // SAFETY: The service is live, the task port is stable and the output
        // slot is exclusive for a type-zero RP1 connection.
        let status = unsafe { IOServiceOpen(service.port(), mach_task_self_, 0, &mut port) };
        drop(service);
        if status != 0 {
            eprintln!("open returned {status:x}");
        }
        check!(status == 0 && port != 0);
        Self(port)
    }

    pub fn method(&self, selector: u32, request: &Request) -> (u32, Reply, usize) {
        let mut reply = Reply::EMPTY;
        let mut bytes = size_of::<Reply>();
        // SAFETY: Request and reply match RP1IO.h. Their full, independent
        // storage is initialized and stays live until the synchronous return.
        let status = unsafe {
            IOConnectCallStructMethod(
                self.0,
                selector,
                request,
                size_of::<Request>(),
                &mut reply,
                &mut bytes,
            )
        };
        (status as u32, reply, bytes)
    }

    pub fn close(self) -> bool {
        // SAFETY: All calls have returned and the connection is consumed once.
        unsafe { IOServiceClose(self.0) == 0 }
    }
}
