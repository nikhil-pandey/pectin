//! Reporting cadence and sampled values for the BCM2712 governor worker.
//! All three deadlines use the time sampled before processing this wakeup.
#![forbid(unsafe_code)]

use super::{Load, MAX_LEVELS, Table};
use core::mem::MaybeUninit;

const PUBLISH_MS: u32 = 2_000;
const SUMMARY_NS: u64 = 60_000_000_000;
pub(crate) const TEXT_BYTES: usize = MAX_LEVELS * 14;

#[repr(C)]
pub(crate) struct Schedule {
    pub period_ns: u64,
    pub next_pmic: u64,
    pub next_publish: u64,
    pub next_summary: u64,
    pub sleep_ms: u32,
    pub sample_rails: bool,
    pub publish: bool,
    pub summarize: bool,
}

fn delay(enabled: bool, sample_ms: u32, multiplier: u32) -> u32 {
    if enabled {
        sample_ms.wrapping_mul(multiplier.max(1))
    } else {
        PUBLISH_MS
    }
}

impl Schedule {
    // Startup already sampled the rails. Publish at the first wakeup.
    pub(crate) fn start(
        now: u64,
        period_s: u32,
        enabled: bool,
        sample_ms: u32,
        multiplier: u32,
    ) -> Self {
        let period_ns = u64::from(period_s) * 1_000_000_000;
        Self {
            period_ns,
            next_pmic: now.wrapping_add(period_ns),
            next_publish: 0,
            next_summary: now.wrapping_add(SUMMARY_NS),
            sleep_ms: delay(enabled, sample_ms, multiplier),
            sample_rails: false,
            publish: false,
            summarize: false,
        }
    }

    // The governor can change the multiplier or give up during a wakeup.
    // The thread only reads sleep_ms after completing the requested reports.
    pub(crate) fn tick(&mut self, now: u64, enabled: bool, sample_ms: u32, multiplier: u32) {
        self.sample_rails = self.period_ns != 0 && now >= self.next_pmic;
        self.publish = now >= self.next_publish || self.sample_rails;
        self.summarize = now >= self.next_summary;
        if self.sample_rails {
            self.next_pmic = now.wrapping_add(self.period_ns);
        }
        if self.publish {
            self.next_publish = now.wrapping_add(u64::from(PUBLISH_MS) * 1_000_000);
        }
        if self.summarize {
            self.next_summary = now.wrapping_add(SUMMARY_NS);
        }
        self.sleep_ms = delay(enabled, sample_ms, multiplier);
    }
}

#[repr(C)]
pub(crate) struct Readings {
    pub core_uv: u64,
    pub core_ua: u64,
    pub arm_hz: u32,
    pub measured_hz: u32,
    pub milli_c: u32,
    pub paired: bool,
}

#[repr(C)]
pub(crate) struct Summary {
    pub average: u64,
    pub average_tenth: u64,
    pub core_uv: u64,
    pub core_ua: u64,
    pub arm_mhz: u32,
    pub measured_mhz: u32,
    pub peak: u32,
    pub peak_tenth: u32,
    pub degrees: u32,
    pub degree_tenth: u32,
}

impl Load {
    pub(crate) fn summarize(
        &mut self,
        table: &Table,
        times: &[u64; MAX_LEVELS],
        sample: &Readings,
        text: &mut [MaybeUninit<u8>; TEXT_BYTES],
        log: impl FnOnce(&Summary, &[MaybeUninit<u8>]),
    ) {
        let avg = self.weighted.checked_div(self.ms).unwrap_or(0);
        table.format_time(times, text);
        let summary = Summary {
            average: avg / 10,
            average_tenth: avg % 10,
            core_uv: if sample.paired { sample.core_uv } else { 0 },
            core_ua: if sample.paired { sample.core_ua } else { 0 },
            arm_mhz: sample.arm_hz / 1_000_000,
            measured_mhz: sample.measured_hz / 1_000_000,
            peak: self.peak / 10,
            peak_tenth: self.peak % 10,
            degrees: sample.milli_c / 1_000,
            degree_tenth: (sample.milli_c % 1_000) / 100,
        };
        log(&summary, text);
        // Start a new reporting window only after the native log call.
        // The previous idle counters and cumulative residency stay intact.
        self.weighted = 0;
        self.ms = 0;
        self.peak = 0;
    }
}
