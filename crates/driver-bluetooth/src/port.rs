//! UARTA pump and serial queues from bluetooth_cyw43455.cpp at 9929916.
//! The native caller takes the port lock for one nonblocking batch.
#![forbid(unsafe_code)]

use crate::h4::{self, BlueToolCommand, ChipReports, H4Commands, H4Receive};
use crate::ring::{RX, Ring, TX};
use crate::session::{Session, Status};
use core::mem::MaybeUninit;
use pectin_driver_serial_stream::state::{
    RX_EMPTY, RX_EVENT, RX_FULL, RX_HIGH, TX_BUSY, TX_EMPTY, TX_FULL, TX_HIGH, TX_LOW,
};

const RX_READY: u32 = 1;
const TX_READY: u32 = 0x20;
const HEADROOM: u32 = 260;

#[repr(u8)]
pub enum Channel {
    Rx,
    Tx,
    State,
}

pub trait Effects {
    fn status(&self) -> u32;
    fn receive(&self) -> u8;
    fn transmit(&self, byte: u8);
    fn now(&self) -> u64;
    fn wake(&self, channel: Channel);
    fn account(&self, tx: bool);
    fn probe(&self, opcode: u16);
    fn select_client(&self, bluetool: bool);
}

#[repr(C)]
pub struct Port<'a> {
    pub rx: Ring<'a, RX>,
    pub tx: Ring<'a, TX>,
    pub flags: &'a mut u32,
    pub last_rx: &'a mut u64,
    pub deliver: &'a mut bool,
    pub receiver: &'a mut H4Receive,
    pub sent: &'a mut H4Commands,
    pub reports: &'a mut ChipReports,
    pub packet: &'a mut [u8; 264],
    pub used: &'a mut u32,
    pub session: &'a mut Session,
}

#[repr(u8)]
pub enum Schedule {
    Progress,
    Interrupt,
    Poll,
}

#[repr(C)]
pub struct Work {
    pub sleep_ns: u64,
    pub schedule: Schedule,
    pub interrupts: u8,
    pub ready: u8,
}

#[repr(C)]
pub struct Transfer {
    pub count: u32,
    pub status: Status,
    pub resume: bool,
}

impl Transfer {
    fn empty(status: Status) -> Self {
        Self {
            count: 0,
            status,
            resume: false,
        }
    }
}

impl Port<'_> {
    fn push_rx(rx: &mut Ring<RX>, flags: &mut u32, io: &impl Effects, bytes: &[u8]) {
        let before = rx.count();
        for &byte in bytes {
            if !rx.push(byte) {
                break;
            }
            io.account(false);
        }
        if rx.count() != before {
            *flags = (*flags & !RX_EMPTY) | RX_EVENT;
            if rx.room() == 0 {
                *flags |= RX_FULL;
            }
            io.wake(Channel::Rx);
            io.wake(Channel::State);
        }
    }

    fn update_tx(&mut self, io: &impl Effects) {
        if self.tx.count() == 0 {
            *self.flags |= TX_EMPTY | TX_LOW;
            *self.flags &= !(TX_HIGH | TX_FULL | TX_BUSY);
            io.wake(Channel::State);
        } else {
            *self.flags &= !(TX_EMPTY | TX_LOW | TX_FULL);
            if self.tx.count() < TX as u32 / 4 {
                *self.flags |= TX_LOW;
            }
            if self.tx.room() == 0 {
                *self.flags |= TX_FULL;
            }
            *self.flags |= TX_BUSY;
        }
        if self.tx.room() != 0 {
            io.wake(Channel::Tx);
        }
    }

    pub fn service(
        &mut self,
        io: &impl Effects,
        bluetool: bool,
        irq: bool,
        last_io: &mut u64,
    ) -> Work {
        let mut work = Work {
            sleep_ns: 0,
            schedule: Schedule::Progress,
            interrupts: 0,
            ready: 0,
        };
        if self.pump(io, bluetool, false) {
            *last_io = io.now();
        } else if irq {
            let rx = u8::from(self.rx.room() >= HEADROOM);
            let tx = u8::from(self.tx.count() != 0);
            work.schedule = Schedule::Interrupt;
            work.sleep_ns = 5_000_000_000;
            work.interrupts = rx | (tx << 1);
            work.ready = (rx * RX_READY as u8) | (tx * TX_READY as u8);
        } else {
            let idle = io.now().wrapping_sub(*last_io);
            work.schedule = Schedule::Poll;
            work.sleep_ns = if idle < 50_000 { 1_000_000 } else { 4_000_000 };
        }
        work
    }

    pub fn pump(&mut self, io: &impl Effects, bluetool: bool, rx_only: bool) -> bool {
        let opened = self.session.open() && !bluetool;
        let mut received = false;
        for _ in 0..64 {
            // Reserve a whole Command Complete even if it spans batches.
            if self.rx.room() < HEADROOM || io.status() & RX_READY == 0 {
                break;
            }
            let byte = io.receive();
            if self.receiver.idle() {
                *self.deliver = opened;
            }
            let bytes = self.receiver.receive(&byte, self.reports);
            if *self.deliver {
                Self::push_rx(&mut self.rx, self.flags, io, bytes);
            }
            if bytes.len() > 1 {
                self.receiver.used = 0;
            }
            received = true;
        }
        if received {
            *self.last_rx = io.now();
        }

        let mut transmitted = false;
        if !rx_only {
            for _ in 0..64 {
                if self.tx.count() == 0 || io.status() & TX_READY == 0 {
                    break;
                }
                let Some(byte) = self.tx.pop() else { break };
                io.transmit(byte);
                self.reports.sent(self.sent.command(byte));
                transmitted = true;
            }
            if transmitted {
                self.update_tx(io);
            }
        }
        received || transmitted
    }

    pub fn discard(&mut self, io: &impl Effects, rx: bool, tx: bool) {
        if rx {
            self.rx.clear();
            *self.deliver = false;
            *self.flags = (*self.flags | RX_EMPTY) & !(RX_FULL | RX_HIGH);
        }
        if tx {
            // Finish the one packet the chip already started. Simulating
            // its suffix on a copy must not advance the live wire parser.
            let mut wire = *self.sent;
            let mut keep = 0;
            while !wire.idle() {
                let Some(byte) = self.tx.peek(keep) else {
                    break;
                };
                wire.command(byte);
                keep += 1;
            }
            self.tx.truncate(keep);
            *self.used = 0;
            self.update_tx(io);
        }
    }

    pub fn enqueue(&mut self, io: &impl Effects, input: &[u8], bluetool: bool) -> Transfer {
        if !self.session.open() {
            return Transfer::empty(Status::Closed);
        }
        let mut sent = 0;
        for &byte in input {
            if bluetool {
                match h4::bluetool_command(self.packet, self.used, byte) {
                    BlueToolCommand::Pending => {}
                    BlueToolCommand::Forward(command) => {
                        for &part in command {
                            if !self.tx.push(part) {
                                break;
                            }
                            io.account(true);
                        }
                    }
                    BlueToolCommand::Answer(opcode, reply) => {
                        Self::push_rx(&mut self.rx, self.flags, io, reply);
                        if matches!(opcode, h4::READ_CHIP_VERSION | h4::READ_LOCAL_VERSION) {
                            io.probe(opcode);
                        }
                    }
                }
            } else {
                if !self.tx.push(byte) {
                    break;
                }
                io.account(true);
            }
            sent += 1;
        }
        self.update_tx(io);
        Transfer {
            count: sent,
            status: if sent as usize == input.len() {
                Status::Ready
            } else {
                Status::Wait
            },
            resume: !bluetool || self.tx.count() != 0,
        }
    }

    pub fn dequeue(
        &mut self,
        output: &mut [MaybeUninit<u8>],
        minimum: u32,
        event: bool,
    ) -> Transfer {
        // Even after close, return queued data when it already meets the minimum.
        if self.rx.count() < minimum.min(output.len() as u32) {
            return Transfer::empty(if self.session.open() {
                Status::Wait
            } else {
                Status::Closed
            });
        }
        let throttled = self.rx.room() < HEADROOM;
        let mut count = 0;
        for slot in output {
            let Some(byte) = self.rx.pop() else { break };
            slot.write(byte);
            count += 1;
        }
        // The single-event API changes only EMPTY. Bulk reads also clear
        // the FULL and HIGH flags on the same transitions as the driver.
        if self.rx.count() == 0 {
            *self.flags |= RX_EMPTY;
            if !event {
                *self.flags &= !(RX_FULL | RX_HIGH);
            }
        } else if !event && self.rx.room() != 0 {
            *self.flags &= !RX_FULL;
        }
        Transfer {
            count,
            status: Status::Ready,
            resume: throttled && self.rx.room() >= HEADROOM,
        }
    }
}
