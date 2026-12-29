//! SDHCI transfer engines from drivers/storage/sdhci/sdhci_bcm2712.cpp at 687344d.
#![forbid(unsafe_code)]

use crate::command::{BLOCK_TIMEOUT, COMPLETE, ERROR, FINISHED, READABLE, Register, TIMEOUT};
use crate::transfer::{self, ADMA, ADMA_COUNTED, PIO};
use Register::*;

#[repr(C)]
pub struct Request {
    pub lba: u64,
    pub descriptor_address: u64,
    pub blocks: u32,
    pub capacity: u32,
    pub read: bool,
    pub high_capacity: bool,
    pub auto_count: bool,
    pub dma: bool,
}

pub trait Port {
    fn wait(&self, mask: u32, ms: u32) -> bool;
    fn read(&self, register: Register) -> u32;
    fn write(&self, register: Register, value: u32);
    fn poll(&self, event: u32, us: u64, spins: u32) -> u32;
    fn deadline(&self, us: u64) -> u64;
    fn expired(&self, end: u64) -> bool;
    fn pause(&self, spin: bool);
    fn block(&self, index: u32);
    fn describe(&self, bytes: u32) -> u32;
    fn clean_table(&self, count: u32);
    fn clean_data(&self, bytes: u32);
    fn error(&self, status: u32, dma: u32, command: u32);
    fn timeout(&self, status: u32);
}

fn error(port: &impl Port, status: u32) {
    let dma = port.read(AdmaError);
    let command = port.read(AutoError) & 0xffff;
    port.write(Interrupt, status);
    port.error(status, dma, command);
}

impl Request {
    fn issue(&self, port: &impl Port, path: u32) {
        let command =
            transfer::transfer(self.lba, self.blocks, self.read, self.high_capacity, path);
        port.write(Block, command.size_count);
        port.write(Argument, command.argument);
        if command.auto_count != 0 {
            port.write(AutoCount, command.auto_count);
        }
        port.write(Issue, command.command);
    }

    pub fn adma(&self, port: &impl Port) -> bool {
        if !self.dma || self.blocks == 0 || self.blocks > self.capacity || !port.wait(3, 1_000) {
            return false;
        }
        let bytes = self.blocks.wrapping_mul(512);
        let count = port.describe(bytes);
        if count == 0 {
            return false;
        }
        // The descriptor writer has released the table before cache
        // maintenance and the first register write that selects ADMA2.
        port.clean_table(count);
        port.clean_data(bytes);
        port.write(Control, port.read(Control) | 0x18);
        port.write(Interrupt, u32::MAX);
        port.write(AddressLow, self.descriptor_address as u32);
        port.write(AddressHigh, (self.descriptor_address >> 32) as u32);
        self.issue(port, if self.auto_count { ADMA_COUNTED } else { ADMA });

        let status = port.poll(FINISHED, 3_000_000, 4096);
        if status & ERROR != 0 {
            error(port, status);
            return false;
        }
        if status & FINISHED == 0 {
            port.timeout(port.read(Interrupt));
            return false;
        }
        port.write(Interrupt, status);
        if self.read {
            port.clean_data(bytes);
            true
        } else {
            port.wait(2, 1_000)
        }
    }

    pub fn pio(&self, port: &impl Port) -> bool {
        if !port.wait(3, 1_000) {
            return false;
        }
        port.write(Control, port.read(Control) & !0x18);
        port.write(Interrupt, u32::MAX);
        self.issue(port, PIO);
        if !wait_event(port, COMPLETE, TIMEOUT, 512) {
            return false;
        }
        let ready = if self.read { READABLE } else { 0x10 };
        for block in 0..self.blocks {
            if !wait_event(port, ready, BLOCK_TIMEOUT, 2048) {
                return false;
            }
            port.block(block);
        }
        wait_event(port, FINISHED, BLOCK_TIMEOUT, 512) && (self.read || port.wait(2, 1_000))
    }
}

// PIO samples interrupt status directly and acknowledges only the awaited
// event on success. A block error skips the command diagnostic registers.
fn wait_event(port: &impl Port, event: u32, us: u64, spins: u32) -> bool {
    let end = port.deadline(us);
    let mut iteration = 0u32;
    loop {
        let status = port.read(Interrupt);
        if status & ERROR != 0 {
            if matches!(event, COMPLETE | FINISHED) {
                error(port, status);
            } else {
                port.write(Interrupt, status);
            }
            return false;
        }
        if status & event != 0 {
            port.write(Interrupt, event);
            return true;
        }
        if port.expired(end) {
            return false;
        }
        port.pause(iteration < spins);
        iteration = iteration.wrapping_add(1);
    }
}
