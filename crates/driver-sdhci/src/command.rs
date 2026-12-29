//! BCM2712 command phases from drivers/storage/sdhci/command.hpp at fa7c578.
#![forbid(unsafe_code)]

#[repr(u32)]
pub enum Register {
    AutoCount = 0x00,
    Block = 0x04,
    Argument = 0x08,
    Issue = 0x0c,
    Control = 0x28,
    Interrupt = 0x30,
    AutoError = 0x3c,
    AdmaError = 0x54,
    AddressLow = 0x58,
    AddressHigh = 0x5c,
}
use Register::*;

pub(crate) const COMPLETE: u32 = 1;
pub(crate) const FINISHED: u32 = 2;
pub(crate) const READABLE: u32 = 32;
pub(crate) const ERROR: u32 = 0x8000;
pub(crate) const TIMEOUT: u64 = 100_000;
const BUSY_TIMEOUT: u64 = 500_000;
pub(crate) const BLOCK_TIMEOUT: u64 = 1_000_000;

#[repr(C)]
pub struct Request {
    pub index: u32,
    pub parameter: u32,
    pub flags: u32,
    pub bytes: u32,
}

pub trait Host {
    fn write(&self, offset: Register, value: u32);
    fn available(&self, mask: u32) -> bool;
    fn poll(&self, event: u32, budget: u64, spins: u32) -> u32;
    fn recover(&self);
    fn inhibited(&self, index: u32);
    fn busy_expired(&self, index: u32);
    fn receive(&self);
    fn reply(&self);
}

impl Request {
    fn busy(&self) -> bool {
        self.flags & 3 == 3
    }

    pub fn start(&self, write: impl Fn(Register, u32)) {
        write(Interrupt, u32::MAX);
        if self.bytes != 0 {
            write(Block, 0x17000 | (self.bytes & 0xfff));
        }
        write(Argument, self.parameter);
        // The controller combines Transfer Mode and Command into one write.
        let code = ((self.index & 63) << 24) | ((self.flags & 255) << 16);
        write(Issue, code | if self.bytes == 0 { 0 } else { 0x10 });
    }

    fn wait(&self, host: &impl Host, event: u32, budget: u64, spins: u32) -> bool {
        let status = host.poll(event, budget, spins);
        if status & (ERROR | event) == event {
            host.write(Interrupt, event);
            return true;
        }
        if status != 0 {
            host.write(Interrupt, status);
        }
        if self.busy() && status & ERROR == 0 && event == FINISHED {
            host.busy_expired(self.index);
        }
        host.recover();
        false
    }

    pub fn execute(&self, host: &impl Host) -> bool {
        // CMD12 must be allowed to stop an ongoing transfer.
        let data = self.bytes != 0;
        let inhibit = if data || (self.busy() && self.index != 12) {
            3
        } else {
            1
        };
        if !host.available(inhibit) {
            if !data {
                host.inhibited(self.index);
            }
            return false;
        }
        self.start(|offset, value| host.write(offset, value));
        let timeout = if self.index == 0 { 10_000 } else { TIMEOUT };
        if !self.wait(host, COMPLETE, timeout, if data { 0 } else { 256 }) {
            return false;
        }
        if data {
            if !self.wait(host, READABLE, BLOCK_TIMEOUT, 0) {
                return false;
            }
            host.receive();
            return self.wait(host, FINISHED, TIMEOUT, 0);
        }
        if self.busy() {
            if !self.wait(host, FINISHED, BUSY_TIMEOUT, 0) {
                return false;
            }
            host.available(2);
        }
        host.reply();
        true
    }
}
