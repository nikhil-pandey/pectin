//! Synchronous PIO responses for bus negotiation and startup disk inspection.
#![forbid(unsafe_code)]

use crate::bus::{Health, Tuner};
use crate::card::CardKey;
use crate::command::Register;
use crate::{engine, retry};

pub(crate) struct Reader<'a, T, B> {
    pub card: &'a T,
    pub blocks: u32,
    pub capacity: u32,
    pub block: B,
}

impl<T: Tuner, B: Fn(u32)> retry::Port for Reader<'_, T, B> {
    fn tuner(&self) -> &impl Tuner {
        self.card
    }
    fn admit(&self, _: u32) -> bool {
        true
    }
    fn settings(&self) -> retry::Settings {
        retry::Settings {
            mhz: 0,
            adma: false,
            low_voltage: false,
            recovering: true,
        }
    }
    fn request(&self) -> engine::Request {
        engine::Request {
            lba: 0,
            descriptor_address: 0,
            blocks: self.blocks,
            capacity: self.capacity,
            read: true,
            high_capacity: true,
            auto_count: false,
            dma: false,
        }
    }
    fn engine(&self) -> impl engine::Port + '_ {
        Pio(&self.block)
    }
    fn absent(&self) -> bool {
        false
    }
    fn health(&self) -> Health {
        Health::default()
    }
    fn identity(&self) -> CardKey {
        CardKey {
            cid: [0; 4],
            blocks: 0,
        }
    }
    fn begin(&self, _: u32) -> bool {
        false
    }
    fn initialize(&self) -> bool {
        false
    }
    fn removed(&self) {}
    fn retune_failed(&self, _: u32) {}
    fn delay_us(&self, _: u32) {}
    fn failed(&self, _: bool) {}
    fn activity(&self, _: bool) {}
    fn publish(&self, _: Health) {}
    fn finish(&self, _: bool) {}
    fn offline(&self, _: u32) {}
}

struct Pio<B>(B);

impl<B: Fn(u32)> engine::Port for Pio<B> {
    fn wait(&self, _: u32, _: u32) -> bool {
        true
    }
    fn read(&self, register: Register) -> u32 {
        if matches!(register, Register::Interrupt) {
            0x23
        } else {
            0
        }
    }
    fn poll(&self, event: u32, _: u64, _: u32) -> u32 {
        event
    }
    fn deadline(&self, us: u64) -> u64 {
        us
    }
    fn expired(&self, _: u64) -> bool {
        true
    }
    fn describe(&self, _: u32) -> u32 {
        0
    }
    fn write(&self, _: Register, _: u32) {}
    fn pause(&self, _: bool) {}
    fn block(&self, index: u32) {
        (self.0)(index)
    }
    fn clean_table(&self, _: u32) {}
    fn clean_data(&self, _: u32) {}
    fn error(&self, _: u32, _: u32, _: u32) {}
    fn timeout(&self, _: u32) {}
}
