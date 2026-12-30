// SPDX-License-Identifier: MIT
//! KMS retraining order from hp_connect and poll_dual_connector in display_bcm2712.cpp.
#![forbid(unsafe_code)]

use super::edid::{EdidMode, cvt_rb};
use super::{HAS_DTD, Mode, Timing};
use crate::link;

#[repr(u8)]
#[derive(PartialEq, Eq)]
pub enum Stage {
    Primary = 0,
    Dual = 1,
    Fallback = 2,
    DualTimings = 3,
    Done = 4,
}

#[repr(C)]
pub struct Search {
    pub stage: Stage,
    pub changed: bool,
    pub next: u8,
    pub boot: Mode,
}

fn in_range(timing: &Timing) -> bool {
    (25_000_000..=600_000_000).contains(&timing.detail.pclk_hz)
}

impl Search {
    /// Yield one timing at a time. The caller asks again only after a failed
    /// native attempt, so a successful modeset never advances this search.
    pub fn next(&mut self, sink: &EdidMode, active: Option<&Timing>, out: &mut Timing) -> bool {
        let timings = sink
            .timings
            .entries
            .iter()
            .take(sink.timings.count as usize);
        let permits = |t: &Timing| {
            link::permits(
                t.detail.pclk_hz,
                u32::from(sink.max_tmds_mhz),
                sink.scdc_supported,
            )
        };

        match self.stage {
            Stage::Done => return false,
            Stage::Primary if self.boot.width >= 640 && self.boot.height >= 480 => {
                // Only the first matching descriptor is tried. Synthesize the
                // requested size solely when no such descriptor was supplied.
                self.stage = Stage::Done;
                if let Some(t) = timings
                    .clone()
                    .find(|t| t.mode() == self.boot && t.flags & HAS_DTD != 0)
                {
                    out.update(t);
                    return permits(out);
                }
                *out = cvt_rb(self.boot.width, self.boot.height, 60);
                return in_range(out) && permits(out);
            }
            Stage::Dual => {
                self.stage = Stage::DualTimings;
                // A changed EDID must still list the active dimensions. Keep
                // the existing refresh only when its pixel clock is allowed.
                if let Some(current) = active
                    && (!self.changed || timings.clone().any(|t| t.mode() == current.mode()))
                    && permits(current)
                {
                    out.update(current);
                    return true;
                }
            }
            _ => {}
        }

        if self.stage != Stage::Fallback {
            // All 32 slots fit in the byte cursor, including the end position.
            for (index, t) in timings.enumerate().skip(usize::from(self.next)) {
                if t.flags & HAS_DTD != 0 && in_range(t) && permits(t) {
                    self.next = (index + 1) as u8;
                    out.update(t);
                    return true;
                }
            }
        }
        // A single output checks blocked() and framebuffer ownership before
        // explicitly requesting this last attempt. Dual outputs always try it.
        let fallback = self.stage != Stage::Primary;
        self.stage = Stage::Done;
        if fallback {
            *out = cvt_rb(1920, 1080, 60);
        }
        fallback
    }
}
