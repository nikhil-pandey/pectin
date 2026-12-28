//! Synchronous command register and data callbacks from native/command.hpp.
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::command::{Host, Register, Request};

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
    receive: unsafe extern "C" fn(*mut c_void),
    reply: unsafe extern "C" fn(*mut c_void),
}

const _: () = {
    assert!(size_of::<Request>() == 16 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, index) == 0 && offset_of!(Request, parameter) == 4);
    assert!(offset_of!(Request, flags) == 8 && offset_of!(Request, bytes) == 12);
    assert!(size_of::<Callbacks>() == 72 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, write) == 8);
    assert!(offset_of!(Callbacks, available) == 16 && offset_of!(Callbacks, poll) == 24);
    assert!(offset_of!(Callbacks, recover) == 32 && offset_of!(Callbacks, inhibited) == 40);
    assert!(offset_of!(Callbacks, busy_expired) == 48 && offset_of!(Callbacks, receive) == 56);
    assert!(offset_of!(Callbacks, reply) == 64);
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

    fn receive(&self) {
        // SAFETY: Native code owns the payload and its matching byte count.
        unsafe { (self.receive)(self.context) }
    }

    fn reply(&self) {
        // SAFETY: Native code owns and checks the optional four-word output.
        unsafe { (self.reply)(self.context) }
    }
}

/// # Safety
/// Pair the synchronous, non-throwing write callback with a live context for
/// the command registers. CMD19 tuning performs the subsequent poll natively.
// SAFETY: native/command.hpp lends the mapped controller for these writes only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_start(request: Request, context: *mut c_void, write: Write) {
    request.start(|register, value| {
        // SAFETY: The four possible register offsets are fixed by Register.
        unsafe { write(context, register as u32, value) }
    });
}

/// # Safety
/// Lend a live, immutable callback record with a matching serialized controller
/// and port. Keep all callbacks synchronous and non-throwing and provide storage
/// for the requested payload or optional four-word response through return.
// SAFETY: native/command.hpp retains both output pointers in the paired context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_execute(request: Request, host: &Callbacks) -> bool {
    request.execute(host)
}
