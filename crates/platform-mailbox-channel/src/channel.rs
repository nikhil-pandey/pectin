//! The startup owner lends one channel for the duration of each synchronous
//! operation. Only the mailbox lock protects the DMA buffer and late replies.

mod device;

use crate::transport;
pub use device::Channel;
use device::Transfer;

#[cfg(all(feature = "simulation", not(target_os = "none")))]
pub(crate) mod simulation;

const DMA_BYTES: usize = 4096;
const DMA_WORDS: usize = DMA_BYTES / size_of::<u32>();
const _: () = assert!(DMA_WORDS == 1024);

pub enum Reply {
    Unavailable,
    Failed,
    Received,
}

/// Only ARM and V3D may be changed under the governor's shared lock.
pub struct Clocks<'a>(&'a Channel);

impl Clocks<'_> {
    fn rate(&self, id: u32, hz: u32) -> Option<u32> {
        let tag = if hz == 0 {
            crate::RATE
        } else {
            crate::clock::SET_RATE
        };
        // Like clk-raspberrypi, let the firmware follow the ARM request
        // with its turbo state. Every rate write sets skip_turbo to zero.
        crate::clock::request(tag, id, hz, 0, |words| self.0.exchange_locked(words))
    }

    pub fn arm(&self, hz: u32) -> Option<u32> {
        self.rate(crate::ARM, hz)
    }

    pub fn v3d(&self, hz: u32) -> Option<u32> {
        self.rate(crate::V3D, hz)
    }
}

impl Channel {
    /// Serialize a policy update and its associated clock requests.
    /// The caller may issue only the supplied locked requests until return.
    pub fn with_clocks<T>(&self, operation: impl FnOnce(&Clocks<'_>) -> T) -> Option<T> {
        if !self.ready() {
            return None;
        }
        let _guard = self.acquire();
        Some(operation(&Clocks(self)))
    }

    pub fn send(&self, words: &mut [u32]) -> bool {
        matches!(self.exchange(words), Reply::Received)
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
        const _: () = assert!(WORDS * 4 <= DMA_BYTES);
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
    fn read_private_otp(&self, words: &mut [u32; 16]) -> bool {
        if !self.ready() {
            return false;
        }
        private_otp_request(words);
        let _guard = self.acquire();
        let received = self.exchange_locked(words);
        // Only a FIFO write submits a request. Clear the same 16 words
        // under the guard without sending another request.
        self.publish(&[0u32; 16]);
        received
    }

    /// Acquire the mailbox for one request. The decoder owns both clocks
    /// after its claim, so reject external writes while under the same lock.
    fn exchange(&self, words: &mut [u32]) -> Reply {
        if !self.ready() {
            return Reply::Unavailable;
        }
        if !(4..=DMA_WORDS).contains(&words.len()) {
            return Reply::Failed;
        }
        let guard = self.acquire();
        let held = guard.claimed && transport::changes_decoder_clock(words);
        let received = !held && self.exchange_locked(words);
        drop(guard);
        if received {
            Reply::Received
        } else {
            Reply::Failed
        }
    }
}

impl Channel {
    /// Vote for one HEVC or ISP clock after the native owner has claimed
    /// both. Only the rate request must recheck the thermal limit. The
    /// predicate runs under the mailbox lock and must never reenter it.
    pub fn vote_decoder_clock(&self, words: &mut [u32], allowed: impl FnOnce() -> bool) -> bool {
        if !self.ready() {
            return false;
        }
        let guard = self.acquire();
        let sent = guard.claimed
            && transport::changes_decoder_clock(words)
            && allowed()
            && self.exchange_locked(words);
        drop(guard);
        sent
    }

    /// Firmware selection is global. Hold one lock across selection,
    /// blanking and restoration even when the first request fails.
    pub fn blank_selected(&self, index: u32, blank: bool) -> bool {
        if !self.ready() || index > 1 {
            return false;
        }
        let _guard = self.acquire();
        crate::display::blank_selected(index, blank, |w| self.exchange_locked(w))
    }

    // Governor clock updates and the display selector already own the lock.
    // Those callers establish readiness and clock policy before sending.
    fn exchange_locked(&self, words: &mut [u32]) -> bool {
        let [_, _, tag, _, ..] = words else {
            return false;
        };
        let tag = *tag;
        if words.len() > DMA_WORDS {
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
