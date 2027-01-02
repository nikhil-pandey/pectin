//! The native owner lends one channel for the duration of each synchronous
//! operation. Only the mailbox lock protects the DMA buffer and late replies.

use crate::transport;
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};

#[cfg(all(feature = "simulation", not(target_os = "none")))]
pub(crate) mod simulation;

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

const PRIVATE_OTP: u32 = 0x30081;

// Copying a constant 64-byte record pulls in the freestanding memcpy
// implementation that uses XNU's reserved x18. Build the frame in place.
fn private_otp_request(words: &mut [u32; 16]) {
    words.fill(0);
    words[0] = 64;
    words[2] = PRIVATE_OTP;
    words[3] = 40;
    words[4] = 40;
    words[6] = 8;
}

/// Synchronous property requests. Native and simulated channels share the
/// command encoding, reply checks and FIFO sequencing through static dispatch.
pub trait Mailbox {
    /// Request the eight private words and clear the transport buffer
    /// before releasing the mailbox. The caller clears its own copy.
    fn read_private_otp(&self, words: &mut [u32; 16]) -> bool;

    fn exchange(&self, words: &mut [u32]) -> Reply;

    /// Send an unlocked VideoCore text command. Return the firmware status
    /// and the number of bytes written before the trailing NUL.
    // Unlike decoder clock measurement, the general VideoCore command advertises
    // only the text capacity and accepts an answered tag regardless of its length.
    #[inline(never)]
    fn command(&self, input: &[u8], output: &mut [u8]) -> Option<(u32, usize)> {
        const CAPACITY: usize = 1024;
        const WORDS: usize = 7 + CAPACITY / 4;
        const _: () = assert!(WORDS * 4 <= 4096);
        if input.len() >= CAPACITY - 1 || output.len() < 2 {
            return None;
        }
        let mut words = [0_u32; WORDS];
        words[0] = (WORDS * 4) as u32;
        words[2] = 0x30080;
        words[3] = CAPACITY as u32;
        for (word, group) in words[6..WORDS - 1].iter_mut().zip(input.chunks(4)) {
            *word = group
                .iter()
                .rev()
                .fold(0, |value, &byte| (value << 8) | u32::from(byte));
        }
        if !matches!(self.exchange(&mut words), Reply::Received) || words[4] & 0x8000_0000 == 0 {
            return None;
        }
        let limit = output.len() - 1;
        let text = words[6..WORDS - 1]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .take(limit)
            .take_while(|&byte| byte != 0);
        let mut length = 0;
        for (slot, byte) in output.iter_mut().zip(text.chain(core::iter::once(0))) {
            *slot = byte;
            length += usize::from(byte != 0);
        }
        Some((words[5], length))
    }
}

impl Mailbox for Channel {
    /// Issue the existing 16-word read-only board OTP request. Clear the
    /// complete DMA frame with the same volatile publisher and DSB SY before
    /// another caller acquires the mailbox, including after a failed reply.
    #[allow(unsafe_code, reason = "The native publisher writes locked mailbox DMA")]
    fn read_private_otp(&self, words: &mut [u32; 16]) -> bool {
        if !self.ready() {
            return false;
        }
        private_otp_request(words);
        (self.lock)();
        let received = self.exchange_locked(words);
        // SAFETY: The mailbox lock still covers the same mapped 16 words.
        // The publisher synchronously copies them and executes the barrier.
        // Only a FIFO write submits a request. No second request is issued.
        unsafe { (self.publish)([0u32; 16].as_ptr(), 16) };
        (self.unlock)();
        received
    }

    /// Acquire the mailbox for one request. The decoder owns both clocks
    /// after its claim, so reject external writes while under the same lock.
    fn exchange(&self, words: &mut [u32]) -> Reply {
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
}

impl Channel {
    /// Snapshot availability before issuing a complete telemetry sequence.
    pub fn ready(&self) -> bool {
        (self.ready)()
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

    /// Firmware selection is global. Hold one lock across selection,
    /// blanking and restoration even when the first request fails.
    pub fn blank_selected(&self, index: u32, blank: bool) -> bool {
        if !self.ready() || index > 1 {
            return false;
        }
        (self.lock)();
        let done = crate::display::blank_selected(index, blank, |w| self.exchange_locked(w));
        (self.unlock)();
        done
    }

    // Native clock updates and the display selector already own the lock.
    // Those callers establish readiness and clock policy before sending.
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
struct Transfer<'a> {
    channel: &'a Channel,
    words: &'a mut [u32],
}

#[allow(
    unsafe_code,
    reason = "native/channel.hpp borrows the local frame and the locked reply counter"
)]
impl transport::Transfer for Transfer<'_> {
    fn now(&self) -> u64 {
        (self.channel.now)()
    }

    fn status(&self) -> u32 {
        (self.channel.status)()
    }

    fn read(&self) -> u32 {
        (self.channel.read)()
    }

    fn write(&mut self, message: u32) {
        (self.channel.write)(message)
    }

    fn delay(&self) {
        (self.channel.delay)()
    }

    fn wait(&self, deadline: u64) {
        (self.channel.wait)(deadline)
    }

    fn barrier(&self) {
        (self.channel.barrier)()
    }

    fn owed(&self) -> u32 {
        // SAFETY: Both entry paths hold the native lock. The aligned counter
        // is live for that entire interval and is never borrowed across a call.
        unsafe { self.channel.owed.read() }
    }

    fn set_owed(&self, count: u32) {
        // SAFETY: The same lock protects the counter from concurrent access.
        unsafe { self.channel.owed.write(count) }
    }

    fn publish(&mut self) -> u32 {
        // SAFETY: Native code copies the initialized frame into its separate
        // 4 KiB arena, issues the publication barrier and returns its bus address.
        unsafe { (self.channel.publish)(self.words.as_ptr(), self.words.len() as u32) }
    }

    fn collect(&mut self) -> &[u32] {
        // SAFETY: The completion barrier precedes copying the entire reply
        // into the same exclusive frame, including partial firmware failures.
        unsafe { (self.channel.collect)(self.words.as_mut_ptr(), self.words.len() as u32) };
        self.words
    }

    fn failure(&self, reason: &CStr, tag: u32, status: u32) {
        // SAFETY: The logger reads the counter while the lock is held and
        // borrows this terminated string only until it returns.
        unsafe { (self.channel.failure)(reason.as_ptr(), tag, status) }
    }
}
