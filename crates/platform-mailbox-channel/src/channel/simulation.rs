//! Synchronous FIFO and DMA storage from tests/drivers/mailbox_fixture.hpp at 7c4949aa.
//! Each fixture owns its reply function and each request owns its DMA buffer.
#![forbid(unsafe_code)]

extern crate std;

use super::{Mailbox, Reply};
use crate::transport;
use core::cell::{Cell, RefCell};
use core::ffi::CStr;
use std::vec::Vec;

pub struct Simulated<F> {
    respond: RefCell<F>,
    immediate: bool,
}

impl<F: FnMut(&mut [u32]) -> bool> Simulated<F> {
    pub fn new(respond: F) -> Self {
        Self {
            respond: RefCell::new(respond),
            immediate: false,
        }
    }

    /// The HDMI mode fixture requires every request to complete without
    /// a delay, deadline wait or transport error.
    pub fn expect_immediate_reply(mut self) -> Self {
        self.immediate = true;
        self
    }

    pub fn send(&self, words: &mut [u32]) -> bool {
        matches!(self.exchange(words), Reply::Received)
    }
}

impl<F: FnMut(&mut [u32]) -> bool> Mailbox for Simulated<F> {
    fn read_private_otp(&self, words: &mut [u32; 16]) -> bool {
        *words = super::PRIVATE_OTP_REQUEST;
        self.send(words)
    }

    fn exchange(&self, words: &mut [u32]) -> Reply {
        if !(4..=1024).contains(&words.len()) {
            return Reply::Failed;
        }
        let tag = words[2];
        let mut device = Device {
            respond: &mut *self.respond.borrow_mut(),
            immediate: self.immediate,
            words,
            dma: Vec::new(),
            message: Cell::new(0),
        };
        let received = transport::exchange(&mut device, tag);
        if tag == super::PRIVATE_OTP_REQUEST[2] {
            device.dma.fill(0);
        }
        if received {
            Reply::Received
        } else {
            Reply::Failed
        }
    }
}

struct Device<'a, F> {
    respond: &'a mut F,
    immediate: bool,
    words: &'a mut [u32],
    dma: Vec<u32>,
    message: Cell<u32>,
}

impl<F: FnMut(&mut [u32]) -> bool> transport::Transfer for Device<'_, F> {
    fn now(&self) -> u64 {
        0
    }

    fn status(&self) -> u32 {
        if self.message.get() == 0 {
            0x4000_0000
        } else {
            0
        }
    }

    fn read(&self) -> u32 {
        self.message.take()
    }

    fn write(&mut self, request: u32) {
        // Fill an omitted message status while preserving explicit errors.
        let ok = (self.respond)(&mut self.dma);
        if ok && self.dma[1] == 0 {
            self.dma[1] = 0x8000_0000;
        } else if !ok && self.dma[1] == 0x8000_0000 {
            self.dma[1] = 0x8000_0001;
        }
        self.message.set(request);
    }

    fn publish(&mut self) -> u32 {
        self.dma.extend_from_slice(self.words);
        0x0600_0000
    }

    fn collect(&mut self) -> &[u32] {
        self.words.copy_from_slice(&self.dma);
        self.words
    }

    // The simulated write always supplies an immediate matching reply.
    fn owed(&self) -> u32 {
        0
    }
    fn set_owed(&self, _: u32) {}
    fn delay(&self) {
        assert!(!self.immediate, "unexpected mailbox delay");
    }
    fn wait(&self, _: u64) {
        assert!(!self.immediate, "unexpected mailbox wait");
    }
    fn barrier(&self) {}
    fn failure(&self, _: &CStr, _: u32, _: u32) {
        assert!(!self.immediate, "unexpected mailbox failure");
    }
}
