//! IOPolledInterface requests from nvme_bcm2712.cpp.
#![forbid(unsafe_code)]

use crate::io::Entry;
use crate::queue::{self, Command, Consumed, Outcome};
use crate::request::Mapping;
use core::num::NonZeroU64;
use pectin_driver_block::block::Chunk;

const WRITE: u32 = 1;
const READ: u32 = 2;
const FLUSH: u32 = 3;

#[repr(C)]
pub struct State {
    pub offset: u64,
    pub lba: u64,
    pub remaining: u64,
    pub done: u64,
    pub chunk: u32,
    pub id: u16,
    pub op: u16,
}

#[repr(u32)]
pub enum Admission {
    Accepted,
    Invalid,
    Unsupported,
}

pub struct Request {
    pub op: u32,
    pub offset: u32,
    pub device_offset: u64,
    pub length: u64,
}

// Initialize the caller's record directly. A returned Result<State, _>
// can require a freestanding memcpy using XNU's reserved x18 register.
pub fn admit(
    state: &mut State,
    request: Request,
    mapped: u64,
    total: u64,
    sector: u32,
) -> Admission {
    let Request {
        op,
        offset,
        device_offset,
        length,
    } = request;
    if !matches!(op, WRITE | READ | FLUSH) {
        return Admission::Unsupported;
    }
    let Some(sector) = NonZeroU64::new(u64::from(sector)) else {
        return Admission::Invalid;
    };
    let offset = u64::from(offset);
    let lba = device_offset / sector;
    let remaining = length / sector;
    if op != FLUSH
        && (length == 0
            || length % sector != 0
            || device_offset % sector != 0
            || offset > mapped
            || length > mapped - offset
            || lba > total
            || remaining > total - lba)
    {
        return Admission::Invalid;
    }
    *state = State {
        offset,
        lba,
        remaining,
        done: 0,
        chunk: 0,
        id: 0,
        op: op as u16,
    };
    Admission::Accepted
}

pub trait Port {
    fn next(&self) -> u16;
    fn store(&self, next: u16, command: &Command) -> u16;
    fn submit(&self, offset: u32, tail: u16);
    fn peek(&self) -> Entry;
    fn acknowledge(&self, offset: u32, consumed: Consumed);
}

pub struct Poller<'a, P, M> {
    pub port: &'a P,
    pub mapping: &'a M,
    pub depth: u32,
    pub stride: u32,
    pub id: u16,
    pub sector: u32,
    pub limit: u32,
}

impl<P: Port, M: Mapping> Poller<'_, P, M> {
    pub fn post(&self, state: &mut State) -> bool {
        let mut command = Command::flush();
        let op = u32::from(state.op);
        if op != FLUSH {
            let Some(maximum) = self.limit.checked_div(self.sector) else {
                return false;
            };
            state.chunk = state.remaining.min(u64::from(maximum)) as u32;
            let chunk = Chunk {
                offset: state.offset,
                lba: state.lba,
                blocks: state.chunk,
                bytes: u64::from(state.chunk) * u64::from(self.sector),
            };
            self.mapping.sync(chunk.offset, chunk.bytes);
            command = Command::transfer(op == WRITE, chunk.lba, chunk.blocks, 0, 0);
            // The poller always prepares its PRPs in the first list page.
            if !self.mapping.build(0, chunk, &mut command) {
                return false;
            }
        }
        let id = self.port.next();
        let next = queue::issue(id, &mut command);
        let tail = self.port.store(next, &command);
        self.port.submit(
            queue::doorbell(self.id, false, self.stride),
            queue::posted(tail, self.depth),
        );
        state.id = id;
        true
    }

    pub fn check(&self, state: &mut State) -> Option<Outcome> {
        loop {
            let entry = self.port.peek();
            if !entry.present {
                return None;
            }
            let consumed = queue::complete(entry.head, self.depth, entry.status, false);
            let outcome = consumed.outcome;
            // Acknowledge every entry, including an outstanding command of
            // a stopped thread. Check the saved ID after ringing the doorbell.
            self.port
                .acknowledge(queue::doorbell(self.id, true, self.stride), consumed);
            if entry.id != state.id {
                continue;
            }
            if outcome != Outcome::Success || u32::from(state.op) == FLUSH {
                return Some(outcome);
            }
            let bytes = u64::from(state.chunk) * u64::from(self.sector);
            if u32::from(state.op) == READ {
                self.mapping.sync(state.offset, bytes);
            }
            state.offset += bytes;
            state.lba += u64::from(state.chunk);
            state.remaining -= u64::from(state.chunk);
            state.done += bytes;
            if state.remaining == 0 {
                return Some(Outcome::Success);
            }
            if !self.post(state) {
                return Some(Outcome::NoRetry);
            }
        }
    }
}
