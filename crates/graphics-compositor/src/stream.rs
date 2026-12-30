//! Command ring positions are absolute byte counts. Only the final memory
//! access uses an offset modulo the ring capacity.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};

pub const RING: u64 = 4 << 20;
pub const HEADER: u64 = 16;
pub const IDLE_NS: u64 = 300_000;
pub const WAIT_NS: u64 = 30_000;
pub const PAUSES: usize = 256;

#[repr(align(128))]
pub struct Aligned<T>(pub T);

pub static HEAD: Aligned<AtomicU64> = Aligned(AtomicU64::new(0));
pub static TAIL: Aligned<AtomicU64> = Aligned(AtomicU64::new(0));
pub static ASLEEP: Aligned<AtomicBool> = Aligned(AtomicBool::new(false));
pub static WAITING: AtomicU32 = AtomicU32::new(0);
pub static AWAITED: AtomicU64 = AtomicU64::new(0);
pub static LOOKING: AtomicU32 = AtomicU32::new(0);

pub fn record_size(bytes: usize) -> Option<u32> {
    if bytes > RING as usize / 8 {
        return None;
    }
    Some((HEADER as u32 + bytes as u32).next_multiple_of(16))
}

pub fn padding(at: u64, size: u32) -> u32 {
    let left = (RING - at % RING) as u32;
    if left < size { left } else { 0 }
}

pub fn following(offset: u64, size: u32) -> u64 {
    let tail = TAIL.0.load(Relaxed);
    let distance = (offset + RING - tail % RING) % RING;
    tail.wrapping_add(distance).wrapping_add(size.into())
}

pub(crate) fn awaited() -> bool {
    AWAITED.load(SeqCst) > TAIL.0.load(Relaxed)
}

// The stream has exactly one consumer. A deferred commit remains at the
// same address until it completes, including when the producer wraps.
#[derive(Default)]
pub(crate) struct Replay {
    asked: Option<usize>,
    since: f64,
    slow_calls: u32,
}

impl Replay {
    // WindowServer can build one update across several commits. Inspect
    // the next records before asking the kernel, since the swap precedes
    // the next update. A failed query always shows the current picture.
    pub(crate) fn shown(
        &mut self,
        record: usize,
        following: bool,
        swapped_or_failed: bool,
        seconds: impl FnOnce() -> f64,
    ) -> Option<bool> {
        if !swapped_or_failed && !following {
            let now = seconds();
            if self.asked != Some(record) {
                self.asked = Some(record);
                self.since = now;
            }
            if !awaited() && now - self.since < 0.004 {
                return None;
            }
        }
        self.asked = None;
        Some(swapped_or_failed || !following)
    }

    pub(crate) fn report_slow(&mut self, elapsed: f64) -> bool {
        if elapsed > 0.1 && self.slow_calls < 60 {
            self.slow_calls += 1;
            return true;
        }
        false
    }
}

pub fn wake_needed() -> bool {
    ASLEEP.0.load(SeqCst) && ASLEEP.0.swap(false, SeqCst)
}

pub fn should_sleep(tail: u64) -> bool {
    ASLEEP.0.store(true, SeqCst);
    // A recorder that already cleared the flag owes the consumer a signal.
    HEAD.0.load(SeqCst) == tail || !ASLEEP.0.swap(false, SeqCst)
}
