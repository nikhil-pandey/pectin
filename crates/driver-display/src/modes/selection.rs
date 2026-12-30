// SPDX-License-Identifier: MIT
//! HDMI timing selection from display_bcm2712.cpp.
#![forbid(unsafe_code)]

use super::edid::{EdidMode, H_POS, PREFERRED, V_POS, cvt_rb};
use super::{Entry, HAS_DTD, Mode, Timing};
use crate::link;
use crate::scanout::Overscan;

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

#[repr(C)]
pub struct Hdr {
    pub ready: bool,
    pub peak: u8,
}

// Ten bits per component use a quarter more characters on the wire.
fn hdr_clock(pixels: u32) -> u32 {
    pixels.wrapping_add(pixels / 4)
}

impl EdidMode {
    /// DisplayAttributes reports receiver support independent of the mode.
    /// ColorElements also needs the cable to carry the requested clock.
    pub fn hdr(&self, pixels: u32) -> Hdr {
        let ready = self.is_hdmi && self.hdr.ready();
        let peak = if ready && pixels != 0 && self.permits_clock(hdr_clock(pixels)) {
            self.hdr.peak_code()
        } else {
            0
        };
        Hdr { ready, peak }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Admission {
    pub stride: u32,
    pub frame_bytes: u32,
    pub is_hdmi: bool,
    pub scdc: bool,
}

impl Timing {
    fn permitted(&self, sink: Option<&EdidMode>) -> bool {
        let pixels = self.detail.pclk_hz;
        let hz = if self.hdr_peak != 0 {
            hdr_clock(pixels)
        } else {
            pixels
        };
        match sink {
            Some(sink) => sink.permits_clock(hz),
            None => link::permits(hz, 0, false),
        }
    }

    /// Recheck HDR against the incoming receiver before allocating a buffer.
    /// A changed receiver may still accept the timing in SDR.
    pub fn admit(&mut self, sink: Option<&EdidMode>) -> Admission {
        if self.hdr_peak != 0 {
            self.hdr_peak = sink.map_or(0, |s| s.hdr(self.detail.pclk_hz).peak);
        }
        let mode = self.mode();
        if !mode.fits_output() || self.detail.pclk_hz < 25_000_000 || !self.permitted(sink) {
            return Admission::default();
        }
        let stride = (mode.width * 4 + 63) & !63;
        let frame_bytes = stride * mode.height;
        if frame_bytes == 0 || frame_bytes > 36 * 1024 * 1024 {
            return Admission::default();
        }
        Admission {
            stride,
            frame_bytes,
            is_hdmi: sink.is_none_or(|s| s.is_hdmi),
            scdc: sink.is_some_and(|s| s.scdc_supported),
        }
    }
}

#[repr(C)]
pub struct Request {
    pub current: Mode,
    pub refresh: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub count: u32,
    pub fixed: bool,
}

#[repr(u8)]
pub enum Status {
    Missing = 0,
    Unsupported = 1,
    Fixed = 2,
    Publish = 3,
    CheckHdr = 4,
    Program = 5,
}

#[repr(C)]
pub struct Selection {
    pub color: u32,
    pub slot: u8,
    pub peak: u8,
    pub status: Status,
}

impl Request {
    pub fn select(&self, entries: &[Entry; 32], sink: Option<&EdidMode>) -> Selection {
        const HDR_COLOR: u32 = 101;
        // Selector 23 normally passes (color, timing). Only try the reverse
        // order if no published timing matches the second argument.
        let modes = entries.iter().take(self.count as usize).enumerate();
        for (id, color) in [(self.arg1, self.arg0), (self.arg0, self.arg1)] {
            if let Some((slot, entry)) = modes.clone().find(|(_, entry)| entry.id == id) {
                let resize = entry.mode != self.current;
                let mut choice = Selection {
                    color,
                    slot: slot as u8,
                    peak: 0,
                    status: Status::Unsupported,
                };
                if self.fixed && resize {
                    return choice;
                }
                if color == HDR_COLOR {
                    choice.peak = sink.map_or(0, |s| s.hdr(entry.detail.pclk_hz).peak);
                    if choice.peak == 0 {
                        return choice;
                    }
                }
                choice.status = if self.fixed {
                    Status::Fixed
                } else if resize || entry.refresh.abs_diff(self.refresh) >= 500 {
                    Status::Program
                } else if color != 0 {
                    Status::CheckHdr
                } else {
                    Status::Publish
                };
                return choice;
            }
        }
        Selection {
            color: 0,
            slot: 0,
            peak: 0,
            status: Status::Missing,
        }
    }
}

impl Selection {
    /// Called after the native KMS support check, including for an unchanged
    /// timing. A zero color ID keeps the existing color selection.
    pub fn timing(
        &self,
        entry: &Entry,
        sink: Option<&EdidMode>,
        hdr: bool,
        out: &mut Timing,
    ) -> Status {
        match self.status {
            Status::Program => {}
            Status::CheckHdr if hdr != (self.peak != 0) => {}
            Status::Publish | Status::CheckHdr => return Status::Publish,
            _ => return Status::Unsupported,
        }
        let d = entry.detail;
        if entry.has_blanking() && (25_000_000..=600_000_000).contains(&d.pclk_hz) {
            out.width = entry.mode.width as u16;
            out.height = entry.mode.height as u16;
            out.refresh = entry.refresh;
            out.detail = d;
            out.flags = entry.flags;
            out.vic = entry.vic;
            out.preferred = false;
        } else {
            let hz = entry.refresh.wrapping_add(500) / 1000;
            *out = cvt_rb(entry.mode.width, entry.mode.height, hz);
        }
        out.hdr_peak = self.peak;
        if out.in_range() && out.permitted(sink) {
            Status::Program
        } else {
            Status::Unsupported
        }
    }
}

impl Entry {
    fn has_blanking(&self) -> bool {
        let d = self.detail;
        self.flags & HAS_DTD != 0
            && u32::from(d.h_blank) > u32::from(d.h_fp) + u32::from(d.h_sw)
            && u32::from(d.v_blank) > u32::from(d.v_fp) + u32::from(d.v_sw)
    }

    /// Preserve the IOAVVideoTimingData word positions used by
    /// publish_iomfb_display_attributes. Several native field names differ.
    pub fn ioav_timing(&self, scan: Option<&Overscan>, words: &mut [u32; 20]) {
        let refresh = ((u64::from(self.refresh) << 16) / 1000) as u32;
        let d = self.detail;
        let detailed = self.has_blanking();
        let [h_fp, h_sw, h_bp, v_fp, v_sw, v_bp] = if detailed {
            [
                u32::from(d.h_fp),
                u32::from(d.h_sw),
                u32::from(d.h_blank - d.h_fp - d.h_sw),
                u32::from(d.v_fp),
                u32::from(d.v_sw),
                u32::from(d.v_blank - d.v_fp - d.v_sw),
            ]
        } else {
            [48, 32, 80, 3, 5, 23]
        };
        let h_total = self.mode.width.wrapping_add(h_fp + h_sw + h_bp);
        let v_total = self.mode.height.wrapping_add(v_fp + v_sw + v_bp);
        let clock = if detailed && d.pclk_hz != 0 {
            d.pclk_hz
        } else {
            let pixels = u64::from(h_total) * u64::from(v_total);
            (pixels.wrapping_mul(u64::from(self.refresh)) / 1000) as u32
        };

        words[0] = 0; // progressive
        words[1] = h_total;
        words[2] = self.mode.width;
        words[3] = h_sw;
        words[4] = h_bp;
        words[5] = h_fp;
        words[6] = (u64::from(v_total) * u64::from(refresh) / 1000) as u32;
        words[7] = u32::from(!detailed || self.flags & H_POS != 0);
        words[8] = 0;
        words[9] = v_total;
        words[10] = self.mode.height;
        words[11] = v_sw;
        words[12] = v_bp;
        words[13] = v_fp;
        words[14] = refresh;
        words[15] = u32::from(detailed && self.flags & V_POS != 0);
        words[16] = 0;
        words[17] = clock;
        words[18] = 0;
        words[19] = scan.map_or(0, |s| {
            u32::from(s.timing(self.flags & PREFERRED != 0, self.vic))
        });
    }
}
