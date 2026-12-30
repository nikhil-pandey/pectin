//! The native owner lends one channel for the duration of each synchronous
//! operation. Only the mailbox lock protects the DMA buffer and late replies.

use crate::transport;
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};

pub enum Reply {
    Unavailable,
    Failed,
    Received,
}

// native/channel.hpp. Only the driver may construct these records. All
// callbacks run on the calling thread, must not throw or reenter the channel,
// and must not retain pointers. The counter pointer keeps this type !Send and
// !Sync, including when the channel is borrowed by a clock transaction.
#[repr(C)]
pub struct Channel {
    ready: extern "C" fn() -> bool,
    lock: extern "C" fn() -> bool,
    unlock: extern "C" fn(),
    now: extern "C" fn() -> u64,
    status: extern "C" fn() -> u32,
    read: extern "C" fn() -> u32,
    write: extern "C" fn(u32),
    delay: extern "C" fn(),
    wait: extern "C" fn(u64),
    owed: *mut u32,
    publish: unsafe extern "C" fn(*const u32, u32) -> u32,
    barrier: extern "C" fn(),
    collect: unsafe extern "C" fn(*mut u32, u32),
    failure: unsafe extern "C" fn(*const c_char, u32, u32),
}

#[repr(C)]
pub struct Sender<'a> {
    channel: &'a Channel,
    locked: bool,
}

const _: () = {
    assert!(size_of::<Channel>() == 112 && align_of::<Channel>() == 8);
    assert!(offset_of!(Channel, ready) == 0 && offset_of!(Channel, lock) == 8);
    assert!(offset_of!(Channel, unlock) == 16 && offset_of!(Channel, now) == 24);
    assert!(offset_of!(Channel, status) == 32 && offset_of!(Channel, read) == 40);
    assert!(offset_of!(Channel, write) == 48 && offset_of!(Channel, delay) == 56);
    assert!(offset_of!(Channel, wait) == 64 && offset_of!(Channel, owed) == 72);
    assert!(offset_of!(Channel, publish) == 80 && offset_of!(Channel, barrier) == 88);
    assert!(offset_of!(Channel, collect) == 96 && offset_of!(Channel, failure) == 104);
    assert!(size_of::<Sender>() == 16 && align_of::<Sender>() == 8);
    assert!(offset_of!(Sender, channel) == 0 && offset_of!(Sender, locked) == 8);
};

impl Sender<'_> {
    pub fn send(&self, words: &mut [u32]) -> bool {
        if self.locked {
            self.channel.exchange_locked(words)
        } else {
            matches!(self.channel.exchange(words), Reply::Received)
        }
    }
}

impl Channel {
    /// Acquire the mailbox for one request. The decoder owns both clocks
    /// after its claim, so reject external writes while under the same lock.
    pub fn exchange(&self, words: &mut [u32]) -> Reply {
        if !(self.ready)() {
            return Reply::Unavailable;
        }
        if !(4..=1024).contains(&words.len()) {
            return Reply::Failed;
        }
        let claimed = (self.lock)();
        let held = claimed && transport::changes_decoder_clock(words);
        let received = !held && self.exchange_locked(words);
        (self.unlock)();
        if received {
            Reply::Received
        } else {
            Reply::Failed
        }
    }

    /// Vote for one HEVC or ISP clock after the native owner has claimed
    /// both. Only the rate request must recheck the thermal limit. The
    /// predicate runs under the mailbox lock and must never reenter it.
    pub fn vote_decoder_clock(&self, words: &mut [u32], allowed: impl FnOnce() -> bool) -> bool {
        if !(self.ready)() {
            return false;
        }
        let claimed = (self.lock)();
        let sent = claimed
            && transport::changes_decoder_clock(words)
            && allowed()
            && self.exchange_locked(words);
        (self.unlock)();
        sent
    }

    // The native sender may already own the lock across a clock update or
    // display selection. In that case it also owns readiness and clock policy.
    fn exchange_locked(&self, words: &mut [u32]) -> bool {
        let [_, _, tag, _, ..] = words else {
            return false;
        };
        let tag = *tag;
        if words.len() > 1024 {
            return false;
        }
        transport::exchange(
            &mut Transfer {
                channel: self,
                words,
            },
            tag,
        )
    }
}

// Only exchange_locked can construct this borrow. Neither the channel nor
// the length of the bounded local frame can change during a transfer.
pub(crate) struct Transfer<'a> {
    channel: &'a Channel,
    words: &'a mut [u32],
}

impl Transfer<'_> {
    pub(crate) fn now(&self) -> u64 {
        (self.channel.now)()
    }

    pub(crate) fn status(&self) -> u32 {
        (self.channel.status)()
    }

    pub(crate) fn read(&self) -> u32 {
        (self.channel.read)()
    }

    pub(crate) fn write(&self, message: u32) {
        (self.channel.write)(message)
    }

    pub(crate) fn delay(&self) {
        (self.channel.delay)()
    }

    pub(crate) fn wait(&self, deadline: u64) {
        (self.channel.wait)(deadline)
    }

    pub(crate) fn barrier(&self) {
        (self.channel.barrier)()
    }
}

#[allow(
    unsafe_code,
    reason = "native/channel.hpp borrows the local frame and the locked reply counter"
)]
impl Transfer<'_> {
    pub(crate) fn owed(&self) -> u32 {
        // SAFETY: Both entry paths hold the native lock. The aligned counter
        // is live for that entire interval and is never borrowed across a call.
        unsafe { self.channel.owed.read() }
    }

    pub(crate) fn set_owed(&self, count: u32) {
        // SAFETY: The same lock protects the counter from concurrent access.
        unsafe { self.channel.owed.write(count) }
    }

    pub(crate) fn publish(&self) -> u32 {
        // SAFETY: Native code copies the initialized frame into its separate
        // 4 KiB arena, issues the publication barrier and returns its bus address.
        unsafe { (self.channel.publish)(self.words.as_ptr(), self.words.len() as u32) }
    }

    pub(crate) fn collect(&mut self) -> &[u32] {
        // SAFETY: The completion barrier precedes copying the entire reply
        // into the same exclusive frame, including partial firmware failures.
        unsafe { (self.channel.collect)(self.words.as_mut_ptr(), self.words.len() as u32) };
        self.words
    }

    pub(crate) fn failure(&self, reason: &CStr, tag: u32, status: u32) {
        // SAFETY: The logger reads the counter while the lock is held and
        // borrows this terminated string only until it returns.
        unsafe { (self.channel.failure)(reason.as_ptr(), tag, status) }
    }
}
