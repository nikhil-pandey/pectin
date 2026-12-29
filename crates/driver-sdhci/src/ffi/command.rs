//! Synchronous command register and data callbacks from native/command.hpp.
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::command::{Host, Register};

type Write = unsafe extern "C" fn(*mut c_void, u32, u32);

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    write: Write,
    available: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    poll: unsafe extern "C" fn(*mut c_void, u32, u64, u32) -> u32,
    recover: unsafe extern "C" fn(*mut c_void),
    inhibited: unsafe extern "C" fn(*mut c_void, u32),
    busy_expired: unsafe extern "C" fn(*mut c_void, u32),
    receive: unsafe extern "C" fn(*mut c_void, *mut u8, u32),
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
}

const _: () = {
    assert!(size_of::<Callbacks>() == 72 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, write) == 8);
    assert!(offset_of!(Callbacks, available) == 16 && offset_of!(Callbacks, poll) == 24);
    assert!(offset_of!(Callbacks, recover) == 32 && offset_of!(Callbacks, inhibited) == 40);
    assert!(offset_of!(Callbacks, busy_expired) == 48 && offset_of!(Callbacks, receive) == 56);
    assert!(offset_of!(Callbacks, read) == 64);
};

impl Host for Callbacks {
    fn write(&self, register: Register, value: u32) {
        // SAFETY: Register restricts writes to the mapped 32-bit command registers.
        unsafe { (self.write)(self.context, register as u32, value) }
    }

    fn available(&self, mask: u32) -> bool {
        // SAFETY: The paired port remains live throughout the inhibit wait.
        unsafe { (self.available)(self.context, mask) }
    }

    fn poll(&self, event: u32, budget: u64, spins: u32) -> u32 {
        // SAFETY: The native port owns all state during a synchronous poll.
        unsafe { (self.poll)(self.context, event, budget, spins) }
    }

    fn recover(&self) {
        // SAFETY: Native code holds the port across the reset.
        unsafe { (self.recover)(self.context) }
    }

    fn inhibited(&self, index: u32) {
        // SAFETY: The live port receives the command index by value.
        unsafe { (self.inhibited)(self.context, index) }
    }

    fn busy_expired(&self, index: u32) {
        // SAFETY: The live port receives the command index by value.
        unsafe { (self.busy_expired)(self.context, index) }
    }

    fn receive(&self, bytes: &mut [u8]) {
        // SAFETY: The port fills this exact payload before returning.
        unsafe { (self.receive)(self.context, bytes.as_mut_ptr(), bytes.len() as u32) }
    }

    fn read(&self, register: Register) -> u32 {
        // SAFETY: The selected 32-bit response register is in the live mapping.
        unsafe { (self.read)(self.context, register as u32) }
    }
}
