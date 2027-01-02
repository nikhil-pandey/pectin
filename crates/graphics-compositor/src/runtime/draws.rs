//! WindowServer draw accounting from graphics/compositor/mfws_glue.inc at 6583b29e.
//! Both the accepted and declined draws arrive outside the compositor mutex.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const INTERVAL: u64 = 270_000_000; // Five seconds at the Pi's 54 MHz timebase.
const REASONS: usize = 17;
const DETAILS: usize = 8;

// mfws_glue.inc verifies the order of the encoder's RVG codes.
pub(crate) const NAMES: [&CStr; REASONS] = [
    c"gpu",
    c"gpu-off",
    c"cpu-only:blend-fn",
    c"cpu-only:tex-fn",
    c"cpu-only:dst-read",
    c"plus-darker",
    c"fs-kind",
    c"qc-op",
    c"qc-input",
    c"wmask0",
    c"prim",
    c"blend-state",
    c"dst-format",
    c"dst-other",
    c"tex-format",
    c"tex-other",
    c"mfws-declined",
];

struct Counters {
    draws: AtomicU64,
    pixels: AtomicU64,
    keys: [AtomicU32; DETAILS],
    detail: [AtomicU64; DETAILS],
}

impl Counters {
    const fn new() -> Self {
        Self {
            draws: AtomicU64::new(0),
            pixels: AtomicU64::new(0),
            keys: [const { AtomicU32::new(0) }; DETAILS],
            detail: [const { AtomicU64::new(0) }; DETAILS],
        }
    }

    fn record(&self, key: u32, pixels: u64) {
        self.draws.fetch_add(1, Relaxed);
        self.pixels.fetch_add(pixels, Relaxed);
        for (count, slot) in self.detail.iter().zip(&self.keys) {
            if count.load(Relaxed) == 0 || slot.load(Relaxed) == key {
                slot.store(key, Relaxed);
                // Zero still reserves the detail slot and contributes one.
                count.fetch_add(pixels.max(1), Relaxed);
                break;
            }
        }
    }

    fn take(&self) -> Count {
        Count {
            draws: self.draws.swap(0, Relaxed),
            pixels: self.pixels.swap(0, Relaxed),
            details: core::array::from_fn(|i| {
                (self.keys[i].load(Relaxed), self.detail[i].swap(0, Relaxed))
            }),
        }
    }
}

pub(crate) struct Count {
    pub(crate) draws: u64,
    pub(crate) pixels: u64,
    pub(crate) details: [(u32, u64); DETAILS],
}

pub(crate) struct Interval {
    pub(crate) rows: [Count; REASONS],
    pub(crate) draws: u64,
    pub(crate) pixels: u64,
}

impl Interval {
    pub(crate) fn percentage(&self, count: &Count) -> f64 {
        100.0 * count.pixels as f64 / self.pixels as f64
    }
}

// These diagnostics publish no GPU state. Counters can reflect overlapping
// draws, including a detail key that changes while a report samples its count.
// Only the thread that advances the interval consumes the counters.
pub(crate) fn record(
    reason: usize,
    detail: u32,
    pixels: u64,
    time: impl FnOnce() -> u64,
) -> Option<Interval> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static COUNTERS: [Counters; REASONS] = [const { Counters::new() }; REASONS];

    COUNTERS[reason].record(detail, pixels);
    let now = time();
    let last = LAST.load(Relaxed);
    if last != 0 && now.wrapping_sub(last) < INTERVAL {
        return None;
    }
    if LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() || last == 0 {
        return None;
    }
    let rows = core::array::from_fn(|i| COUNTERS[i].take());
    let mut draws = 0u64;
    let mut pixels = 0u64;
    for row in &rows {
        draws = draws.wrapping_add(row.draws);
        pixels = pixels.wrapping_add(row.pixels);
    }
    Some(Interval {
        rows,
        draws,
        pixels: pixels.max(1),
    })
}
