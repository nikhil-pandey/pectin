//! FIFO sequencing while the caller holds the mailbox lock. The native driver
//! owns the shared DMA arena, barriers and interrupt wait protocol.

const TIMEOUT_US: u64 = 200_000;
const EMPTY: u32 = 0x4000_0000;
const FULL: u32 = 0x8000_0000;
const PROPERTY_CHANNEL: u32 = 8;

pub trait Fifo {
    fn now(&self) -> u64;
    fn status(&self) -> u32;
    fn read(&self) -> u32;
    fn write(&self, message: u32);
    fn delay(&self);
    fn wait(&self, deadline: u64);
}

// A late reply uses the same address as our next request. Wait for owed
// replies first, then discard any remaining FIFO data before reusing DMA.
pub fn drain(fifo: &impl Fifo, mut owed: u32) {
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

#[repr(u32)]
pub enum Reply {
    Received = 0,
    Full = 1,
    Timeout = 2,
}

pub fn send(fifo: &impl Fifo, address: u32) -> Reply {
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
