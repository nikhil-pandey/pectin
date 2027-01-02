// SPDX-License-Identifier: MIT
//! Presentation history from drivers/display/{swap,transfer,display_bcm2712}.hpp at 0016faa2.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum ConversionEvent {
    Rejected,
    Copied,
    Failed,
    Expired,
    Superseded,
    Early,
    OtherHeld,
    Acquire,
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum CopyResult {
    Done,
    Fault,
    InvalidTarget,
    NoSurface,
    Unsupported,
    NoConversion,
    Mapping,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CopyTiming {
    pub hardware_us: u64,
    pub buffers_us: u64,
}

// Each counter has one independent relaxed reader on the sensor thread.
// Only the separate damage flags require the presentation lock.
#[repr(C)]
#[derive(Default)]
pub struct Rejection<T> {
    pub invalid: T,
    pub missing: T,
    pub unsupported: T,
    pub unconverted: T,
    pub mapping: T,
    pub before_acquire: T,
    pub present_us: T,
    pub acquire_us: T,
    pub hardware_us: T,
    pub buffers_us: T,
    pub resolve_us: T,
}

#[repr(C)]
#[derive(Default)]
pub struct Presentation<T> {
    pub rejected: T,
    pub copies: T,
    pub failures: T,
    pub expired: T,
    pub superseded: T,
    pub early: T,
    pub early_superseded: T,
    pub other_held: T,
    pub rejection: Rejection<T>,
}

pub type Counters = Presentation<AtomicU64>;

impl Counters {
    pub fn snapshot(&self, out: &mut Presentation<u64>) {
        out.rejected = self.rejected.load(Relaxed);
        out.copies = self.copies.load(Relaxed);
        out.failures = self.failures.load(Relaxed);
        out.expired = self.expired.load(Relaxed);
        out.superseded = self.superseded.load(Relaxed);
        out.early = self.early.load(Relaxed);
        out.early_superseded = self.early_superseded.load(Relaxed);
        out.other_held = self.other_held.load(Relaxed);
        let from = &self.rejection;
        let to = &mut out.rejection;
        to.invalid = from.invalid.load(Relaxed);
        to.missing = from.missing.load(Relaxed);
        to.unsupported = from.unsupported.load(Relaxed);
        to.unconverted = from.unconverted.load(Relaxed);
        to.mapping = from.mapping.load(Relaxed);
        to.before_acquire = from.before_acquire.load(Relaxed);
        to.present_us = from.present_us.load(Relaxed);
        to.acquire_us = from.acquire_us.load(Relaxed);
        to.hardware_us = from.hardware_us.load(Relaxed);
        to.buffers_us = from.buffers_us.load(Relaxed);
        to.resolve_us = from.resolve_us.load(Relaxed);
    }

    // Only failed preparations contribute time. Releasing the locks is
    // included in the time left after the hardware and buffer waits.
    pub fn record(
        &self,
        why: CopyResult,
        present: u64,
        acquire: u64,
        waits: CopyTiming,
        total: u64,
    ) {
        let counters = &self.rejection;
        let reason = match why {
            CopyResult::Done | CopyResult::Fault => return,
            CopyResult::InvalidTarget => &counters.invalid,
            CopyResult::NoSurface => &counters.missing,
            CopyResult::Unsupported => &counters.unsupported,
            CopyResult::NoConversion => &counters.unconverted,
            CopyResult::Mapping => &counters.mapping,
        };
        reason.fetch_add(1, Relaxed);
        counters.present_us.fetch_add(present, Relaxed);
        counters.acquire_us.fetch_add(acquire, Relaxed);
        counters.hardware_us.fetch_add(waits.hardware_us, Relaxed);
        counters.buffers_us.fetch_add(waits.buffers_us, Relaxed);
        let resolved = total
            .saturating_sub(waits.hardware_us)
            .saturating_sub(waits.buffers_us);
        if resolved != 0 {
            counters.resolve_us.fetch_add(resolved, Relaxed);
        }
    }
}

#[repr(C)]
pub struct ConversionState {
    pub invalid: bool,
    pub early_swap: bool,
}

impl ConversionState {
    // Rejections never reach the GPU. A submitted copy can change a buffer
    // even when it subsequently fails.
    pub fn update(&mut self, stats: &Counters, event: ConversionEvent) -> bool {
        use ConversionEvent::*;
        let counter = match event {
            Rejected => &stats.rejected,
            Copied => {
                self.invalid = true;
                &stats.copies
            }
            Failed => {
                self.invalid = true;
                &stats.failures
            }
            Expired => {
                self.invalid = true;
                &stats.expired
            }
            Superseded => {
                if self.early_swap {
                    stats.early_superseded.fetch_add(1, Relaxed);
                }
                &stats.superseded
            }
            Early => {
                self.early_swap = true;
                &stats.early
            }
            OtherHeld => &stats.other_held,
            Acquire => {
                let redraw = self.invalid;
                self.invalid = false;
                self.early_swap = false;
                return redraw;
            }
        };
        counter.fetch_add(1, Relaxed);
        false
    }

    pub fn reject_before_acquire(
        &mut self,
        stats: &Counters,
        present: u64,
        waits: CopyTiming,
        total: u64,
    ) {
        stats.rejection.before_acquire.fetch_add(1, Relaxed);
        stats.record(CopyResult::NoConversion, present, 0, waits, total);
        self.update(stats, ConversionEvent::Rejected);
    }

    pub fn finish(&mut self, stats: &Counters, current: bool, draw: u32) {
        // An untouched back buffer keeps its old contents. For a completed
        // draw the original buffer must still belong to this request.
        if draw != 2 && !(current && draw == 0) {
            self.update(stats, ConversionEvent::Failed);
        }
    }
}

// At most one primary flip is outstanding. Cursor-only changes and
// repeated observations of the same list leave these counts unchanged.
pub fn observe(
    armed: u64,
    confirmed: &mut u64,
    uncertain: &mut u64,
    arm: bool,
    observed: bool,
) -> u64 {
    if armed != confirmed.wrapping_add(*uncertain) {
        let counter = if observed { confirmed } else { uncertain };
        *counter = counter.wrapping_add(1);
    }
    armed.wrapping_add(u64::from(arm))
}
