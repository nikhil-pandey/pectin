//! FIFO sequencing while the caller holds the mailbox lock. The native driver
//! owns the shared DMA arena, barriers and interrupt wait protocol.
#![forbid(unsafe_code)]

use core::ffi::CStr;

/// One locked transfer. Publishing and collecting use the same bounded
/// frame, with a separate DMA buffer owned by the device in between.
pub(crate) trait Transfer {
    fn now(&self) -> u64;
    fn status(&self) -> u32;
    fn read(&self) -> u32;
    fn write(&mut self, message: u32);
    fn delay(&self);
    fn wait(&self, deadline: u64);
    fn barrier(&self);
    fn owed(&self) -> u32;
    fn set_owed(&self, count: u32);
    fn publish(&mut self) -> u32;
    fn collect(&mut self) -> &[u32];
    fn failure(&self, reason: &CStr, tag: u32, status: u32);
}

const TIMEOUT_US: u64 = 200_000;
pub(crate) const EMPTY: u32 = 0x4000_0000;
const FULL: u32 = 0x8000_0000;
const PROPERTY_CHANNEL: u32 = 8;

pub fn changes_decoder_clock(words: &[u32]) -> bool {
    // SET_CLOCK_STATE or SET_CLOCK_RATE, targeting the ISP or HEVC clock.
    matches!(words, [_, _, 0x38001 | 0x38002, _, _, 7 | 11, _, _, ..])
}

pub fn exchange(io: &mut impl Transfer, tag: u32) -> bool {
    drain(io, io.owed());
    io.set_owed(0);
    let address = io.publish();
    match send(io, address) {
        Reply::Full => {
            io.failure(c"write FIFO full", tag, io.status());
            return false;
        }
        Reply::Timeout => {
            io.barrier();
            io.set_owed(1);
            io.failure(c"no reply", tag, io.status());
            return false;
        }
        Reply::Received => io.barrier(),
    }
    let [_, status, ..] = io.collect() else {
        return false;
    };
    let status = *status;
    if status != 0x8000_0000 {
        io.failure(c"firmware returned an error code", tag, status);
        return false;
    }
    true
}

// A late reply uses the same address as our next request. Wait for owed
// replies first, then discard any remaining FIFO data before reusing DMA.
fn drain(fifo: &impl Transfer, mut owed: u32) {
    let start = fifo.now();
    while owed != 0 && fifo.now().wrapping_sub(start) < TIMEOUT_US {
        if fifo.status() & EMPTY != 0 {
            fifo.delay();
        } else if fifo.read() & 0xf == PROPERTY_CHANNEL {
            owed -= 1;
        }
    }
    for _ in 0..64 {
        if fifo.status() & EMPTY != 0 {
            break;
        }
        fifo.read();
    }
}

enum Reply {
    Received,
    Full,
    Timeout,
}

fn send(fifo: &mut impl Transfer, address: u32) -> Reply {
    let start = fifo.now();
    loop {
        if fifo.now().wrapping_sub(start) >= TIMEOUT_US {
            return Reply::Full;
        }
        if fifo.status() & FULL == 0 {
            break;
        }
        fifo.delay();
    }
    let message = (address & !0xf) | PROPERTY_CHANNEL;
    fifo.write(message);

    let deadline = fifo.now().wrapping_add(TIMEOUT_US);
    let mut spins = 0u32;
    while fifo.now() < deadline {
        if fifo.status() & EMPTY != 0 {
            if spins < 16 {
                fifo.delay();
            } else {
                fifo.wait(deadline);
            }
        } else if fifo.read() == message {
            return Reply::Received;
        }
        spins = spins.wrapping_add(1);
    }
    Reply::Timeout
}
