//! Serial entry points and the UARTA worker from bluetooth_cyw43455.cpp
//! at d98e877e. No queue borrow survives a sleep or lock transition.
#![forbid(unsafe_code)]

use crate::h4::{ChipReports, Publication};
use crate::port::{Channel, Effects, Port, Schedule, Work};
use crate::session::{Action, Status};
use core::mem::MaybeUninit;

pub const SUCCESS: i32 = 0;
pub const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
pub const EXCLUSIVE: i32 = 0xe000_02c5u32 as i32;
pub const NOT_OPEN: i32 = 0xe000_02cdu32 as i32;
pub const ABORTED: i32 = 0xe000_02ebu32 as i32;

pub enum Wait {
    Acquire,
    Rx,
    Tx,
    State,
}

pub trait Locked {
    fn with_port<T>(&mut self, work: impl FnOnce(&mut Port<'_>) -> T) -> T;
    fn interrupted(&mut self, wait: Wait) -> bool;
    fn poll(&mut self, ns: u64) -> bool;
}

pub trait Device: Effects {
    fn lock(&self) -> impl Locked;
    fn process(&self, name: &mut [u8; 32]);
    fn bluetool(&self) -> bool;
    fn irq(&self) -> bool;
    fn wake_worker(&self);
    fn wake_acquire(&self);
    fn interrupt(&self, work: Work) -> bool;
    fn publish(&self, report: &ChipReports, chip: bool);
}

// Under the interrupt lock, consume an existing notification first. Check
// the UART again after enabling delivery to close the missed-wakeup window.
pub fn arm(pending: &mut bool, work: Work, io: &impl Effects, mut enable: impl FnMut(u8)) -> bool {
    if core::mem::take(pending) {
        return false;
    }
    enable(work.interrupts);
    if io.status() & u32::from(work.ready) != 0 {
        enable(0);
        return false;
    }
    true
}

// One step can release the lock and wait. A hosted UART returns false
// when its simulated thread blocks. The real thread resumes in the loop.
pub fn step(io: &impl Device, last_io: &mut u64) -> bool {
    let mut guard = io.lock();
    let mut before = ChipReports::default();
    let mut report = ChipReports::default();
    let work = guard.with_port(|port| {
        port.reports.snapshot(&mut before);
        let work = port.service(io, io.bluetool(), io.irq(), last_io);
        if matches!(work.schedule, Schedule::Progress) {
            port.reports.snapshot(&mut report);
        }
        work
    });
    match work.schedule {
        Schedule::Progress => {
            drop(guard);
            match report.publication(&before) {
                Publication::Unchanged => {}
                Publication::Counters => io.publish(&report, false),
                Publication::WithChip => io.publish(&report, true),
            }
            true
        }
        Schedule::Interrupt => {
            drop(guard);
            io.interrupt(work)
        }
        Schedule::Poll => guard.poll(work.sleep_ns),
    }
}

pub fn acquire(io: &impl Device, sleep: bool, name: &mut [u8; 32]) -> i32 {
    let mut guard = io.lock();
    while guard.with_port(|port| port.session.acquired) {
        if !sleep {
            return EXCLUSIVE;
        }
        if guard.interrupted(Wait::Acquire) {
            return ABORTED;
        }
    }
    io.process(name);
    guard.with_port(|port| port.acquire(io, name));
    io.wake_worker();
    SUCCESS
}

pub fn release(io: &impl Device) -> i32 {
    let mut guard = io.lock();
    if !guard.with_port(|port| port.release(io)) {
        return NOT_OPEN;
    }
    io.wake_worker();
    io.wake(Channel::State);
    io.wake(Channel::Rx);
    io.wake(Channel::Tx);
    io.wake_acquire();
    SUCCESS
}

pub fn execute(io: &impl Device, event: u32, data: u32) -> i32 {
    let mut guard = io.lock();
    match guard.with_port(|port| port.execute(io, event, data, io.bluetool())) {
        Action::Closed => return NOT_OPEN,
        Action::WakeWorker => io.wake_worker(),
        Action::Done => {}
    }
    SUCCESS
}

pub fn enqueue(io: &impl Device, bytes: &[u8], count: &mut u32, sleep: bool) -> i32 {
    *count = 0;
    if bytes.is_empty() {
        return SUCCESS;
    }
    let mut guard = io.lock();
    // Writers that sleep for space continue the original kind of transfer.
    let bluetool = io.bluetool();
    let mut sent = 0u32;
    loop {
        let remaining = bytes.get(sent as usize..).unwrap_or_default();
        let result = guard.with_port(|port| port.enqueue(io, remaining, bluetool));
        sent = sent.wrapping_add(result.count);
        if matches!(result.status, Status::Closed) {
            *count = sent;
            return NOT_OPEN;
        }
        if bluetool {
            *count = sent;
        }
        if result.resume {
            io.wake_worker();
        }
        if matches!(result.status, Status::Ready) || !sleep {
            if !bluetool {
                *count = sent;
            }
            return SUCCESS;
        }
        if guard.interrupted(Wait::Tx) {
            *count = sent;
            return ABORTED;
        }
    }
}

pub fn dequeue(
    io: &impl Device,
    bytes: &mut [MaybeUninit<u8>],
    count: &mut u32,
    minimum: u32,
) -> i32 {
    *count = 0;
    if bytes.is_empty() {
        return SUCCESS;
    }
    let mut guard = io.lock();
    loop {
        let result = guard.with_port(|port| port.dequeue(bytes, minimum, false));
        match result.status {
            Status::Ready => {
                if result.resume {
                    io.wake_worker();
                }
                *count = result.count;
                return SUCCESS;
            }
            Status::Closed => return NOT_OPEN,
            Status::Wait => {
                if guard.interrupted(Wait::Rx) {
                    return ABORTED;
                }
            }
        }
    }
}
