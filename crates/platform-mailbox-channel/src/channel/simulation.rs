//! Synchronous FIFO and DMA storage from tests/drivers/mailbox_fixture.hpp at 93653ac9.

extern crate std;

use super::Channel;
use core::cell::RefCell;
use core::ffi::c_char;
use std::vec::Vec;

#[derive(Default)]
struct Device {
    frame: Vec<u32>,
    reply: Vec<u32>,
    message: u32,
}

// The callback table has no context argument. Each test thread gets a
// separate DMA buffer, canned reply and single-entry FIFO.
std::thread_local! {
    static DEVICE: RefCell<Device> = RefCell::default();
}

impl Channel {
    /// Supply a reply for a frame of the same length. An empty reply leaves
    /// the request unanswered. All transfers finish on this thread.
    pub fn with_reply(reply: &[u32], run: impl FnOnce(&Self)) {
        let previous = DEVICE.replace(Device {
            reply: reply.to_vec(),
            ..Device::default()
        });
        let mut owed = 0;
        run(&Self {
            ready,
            lock,
            unlock: noop,
            now,
            status,
            read,
            write,
            delay: noop,
            wait,
            owed: &mut owed,
            publish,
            barrier: noop,
            collect,
            failure,
        });
        DEVICE.replace(previous);
    }
}

extern "C" fn ready() -> bool {
    true
}

extern "C" fn lock() -> bool {
    false
}

extern "C" fn noop() {}
extern "C" fn wait(_: u64) {}
extern "C" fn failure(_: *const c_char, _: u32, _: u32) {}

extern "C" fn now() -> u64 {
    0
}

extern "C" fn status() -> u32 {
    DEVICE.with_borrow(|device| if device.message == 0 { 0x4000_0000 } else { 0 })
}

extern "C" fn read() -> u32 {
    DEVICE.with_borrow_mut(|device| core::mem::take(&mut device.message))
}

extern "C" fn write(request: u32) {
    DEVICE.with_borrow_mut(|device| {
        if device.reply.len() == device.frame.len() {
            device.frame.copy_from_slice(&device.reply);
        }
        device.message = request;
    });
}

#[allow(
    unsafe_code,
    reason = "Copy the channel's borrowed request into simulated DMA storage"
)]
unsafe extern "C" fn publish(frame: *const u32, count: u32) -> u32 {
    // SAFETY: Transfer::publish lends exactly count initialized words until return.
    let request = unsafe { core::slice::from_raw_parts(frame, count as usize) };
    DEVICE.with_borrow_mut(|device| device.frame = request.to_vec());
    0x0600_0000
}

#[allow(
    unsafe_code,
    reason = "Return the simulated DMA contents to the channel"
)]
unsafe extern "C" fn collect(frame: *mut u32, count: u32) {
    // SAFETY: Transfer::collect exclusively lends the same count words
    // after the barrier. The simulated DMA allocation is separate.
    let output = unsafe { core::slice::from_raw_parts_mut(frame, count as usize) };
    DEVICE.with_borrow(|device| output.copy_from_slice(&device.frame));
}
