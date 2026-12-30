// SPDX-License-Identifier: MIT
//! HDMI timing selection from display_bcm2712.cpp.
#![forbid(unsafe_code)]

use super::edid::{EdidMode, cvt_rb};
use super::{HAS_DTD, Mode, Timing};
use crate::link;

impl Timing {
    pub(super) fn in_range(&self) -> bool {
        (25_000_000..=600_000_000).contains(&self.detail.pclk_hz)
    }
}

impl EdidMode {
    pub(super) fn permits_clock(&self, hz: u32) -> bool {
        link::permits(hz, u32::from(self.max_tmds_mhz), self.scdc_supported)
    }

    /// Both boot and hot-plug use the first matching detailed timing. Only
    /// synthesize a 60 Hz request when that descriptor is missing.
    pub(super) fn requested(&self, mode: Mode, out: &mut Timing) -> bool {
        let mut timings = self
            .timings
            .entries
            .iter()
            .take(self.timings.count as usize);
        if let Some(t) = timings.find(|t| t.mode() == mode && t.flags & HAS_DTD != 0) {
            out.update(t);
            return true;
        }
        *out = cvt_rb(mode.width, mode.height, 60);
        out.in_range()
    }
}

#[repr(C)]
pub struct Boot {
    pub current: Mode,
    pub requested: Mode,
    pub specified: bool,
    pub dual: bool,
    pub secondary: bool,
    pub captured: bool,
}

impl Boot {
    pub fn select(&self, sink: &EdidMode, out: &mut Timing) -> bool {
        if sink.timings.count == 0 {
            return false;
        }
        if self.specified && !self.dual && !self.secondary {
            if !sink.requested(self.requested, out) {
                return false;
            }
        } else {
            let first = &sink.timings.entries[0];
            if first.flags & HAS_DTD == 0 || !first.in_range() {
                return false;
            }
            out.update(first);
        }

        // Primary link admission belongs to the paired or single modeset.
        // The independent secondary checks its cable before acquiring a lock.
        if self.secondary && !sink.permits_clock(out.detail.pclk_hz) {
            return false;
        }
        let force = if self.secondary {
            !self.captured
        } else {
            self.dual
        };
        force || out.mode() != self.current || out.refresh.abs_diff(60_000) >= 500
    }
}
