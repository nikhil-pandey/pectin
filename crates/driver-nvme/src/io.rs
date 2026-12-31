//! Ordinary I/O queue from drivers/storage/nvme/nvme_bcm2712.cpp.
//! Only native code accesses the live rings, slots and wakeup events.
#![forbid(unsafe_code)]

use crate::queue::{self, Command, Consumed, Outcome};

const SLOT_BITS: u32 = 5;
pub const TIMEOUT_US: u64 = 5_000_000;

#[repr(C)]
pub struct Entry {
    pub head: u16,
    pub id: u16,
    pub status: u16,
    pub present: bool,
}

pub trait Completions {
    fn peek(&self) -> Entry;
    fn finish(&self, slot: u32, id: u16, consumed: Consumed);
    fn acknowledge(&self, offset: u32);
}

// Both the interrupt handler and a synchronous waiter hold the IRQ lock.
// Take a fresh native snapshot on every iteration. The polled path has a
// separate owner and must never lend Rust a reference to the shared cursor.
pub fn reap(port: &impl Completions, depth: u32, id: u16, stride: u32) {
    let mut reaped = false;
    loop {
        let entry = port.peek();
        if !entry.present {
            break;
        }
        let consumed = queue::complete(entry.head, depth, entry.status, false);
        let slot = u32::from(entry.id) & ((1 << SLOT_BITS) - 1);
        port.finish(slot, entry.id, consumed);
        reaped = true;
    }
    if reaped {
        port.acknowledge(queue::doorbell(id, true, stride));
    }
}

#[repr(C)]
pub struct Submission {
    pub depth: u32,
    pub stride: u32,
    pub id: u16,
    pub generation: u16,
    pub tail: u16,
    pub interrupts: bool,
    pub online: bool,
}

pub trait Port {
    fn claim(&self, wait: bool) -> Option<u32>;
    fn begin(&self) -> Submission;
    fn store(&self, slot: u32, generation: u16, next: u16, command: &Command);
    fn ring(&self, offset: u32, interrupts: bool);
    fn deadline(&self) -> u64;
    fn wait(&self, slot: u32, deadline: u64) -> Outcome;
    fn release(&self, slot: u32, outcome: Outcome);
    fn record(&self, write: bool);
}

// Each submission owns its private commands, including during a retry.
// The IRQ lock spans the whole batch, including the single SQ doorbell.
pub fn submit<'a>(
    port: &impl Port,
    commands: impl Iterator<Item = (u32, &'a mut Command)>,
) -> bool {
    let mut queue = port.begin();
    if !queue.online {
        return false;
    }
    for (slot, command) in commands {
        queue.generation = queue.generation.wrapping_add(1);
        if queue.generation & 0x3ff == 0 {
            queue.generation = 1;
        }
        let tag = ((queue.generation & 0x3ff) << SLOT_BITS) | slot as u16;
        command.tag(tag);
        queue.tail = queue::posted(queue.tail, queue.depth);
        port.store(slot, queue.generation, queue.tail, command);
    }
    port.ring(
        queue::doorbell(queue.id, false, queue.stride),
        queue.interrupts,
    );
    true
}

pub fn execute(port: &impl Port, slot: u32, command: &mut Command) -> Outcome {
    if !submit(port, core::iter::once((slot, command))) {
        return Outcome::OutOfSync;
    }
    port.wait(slot, port.deadline())
}

// Acquisition can trigger a controller reset. A retry always starts with a
// fresh slot, after releasing the previous slot and recording any error.
pub fn run(
    command: &mut Command,
    mut attempt: impl FnMut(&mut Command) -> Option<Outcome>,
) -> bool {
    let mut repeated = false;
    while let Some(outcome) = attempt(command) {
        if outcome == Outcome::Success {
            return true;
        }
        if !queue::retry(command.word[0], outcome, repeated) {
            break;
        }
        repeated = true;
    }
    false
}

pub fn command(port: &impl Port, command: &mut Command) -> bool {
    run(command, |command| {
        let slot = port.claim(true)?;
        let outcome = execute(port, slot, command);
        port.release(slot, outcome);
        Some(outcome)
    })
}
