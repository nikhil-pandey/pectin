//! Mailbox timing assembly from decoded monitor data. Keep discovery order since the
//! display driver uses the first matching timing when it publishes the mode table.

use super::{Detail, HAS_DTD, Timing};

const PREFERRED: u8 = 1;
const H_POS: u8 = 4;
const V_POS: u8 = 8;

#[repr(C)]
pub struct Preference {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub width_mm: u32,
    pub height_mm: u32,
    pub width_cm: u32,
    pub height_cm: u32,
}

impl Preference {
    // The first progressive base descriptor sets the preference even if the
    // output limits later prevent adding that timing to the list.
    fn base(&mut self, timing: &mut Timing, width_mm: u32, height_mm: u32) {
        if self.width == 0 {
            self.width = timing.width.into();
            self.height = timing.height.into();
            self.refresh = timing.refresh;
            self.width_mm = width_mm;
            self.height_mm = height_mm;
            timing.preferred = true;
            timing.flags |= PREFERRED;
        }
    }

    pub fn finish(&mut self, first: Option<&Timing>) -> bool {
        if self.width == 0 {
            let Some(timing) = first else {
                return false;
            };
            self.width = timing.width.into();
            self.height = timing.height.into();
            self.refresh = timing.refresh;
        }

        // Some capture bridges report 5:4 physical dimensions for a 16:9 image.
        // Keep the base size within 15% of the native aspect, then try the DTD.
        let consistent = |width: u32, height: u32| {
            let lhs = u64::from(width) * u64::from(self.height);
            let rhs = u64::from(height) * u64::from(self.width);
            lhs != 0 && rhs != 0 && lhs.abs_diff(rhs) * 100 <= rhs * 15
        };
        if !consistent(self.width_cm, self.height_cm) {
            if self.width_mm >= 100
                && self.height_mm >= 100
                && consistent(self.width_mm, self.height_mm)
            {
                self.width_cm = (self.width_mm + 5) / 10;
                self.height_cm = (self.height_mm + 5) / 10;
            } else {
                // Native detailed timings and every accepted entry have a nonzero height.
                let Some(width) = (30 * self.width + self.height / 2).checked_div(self.height)
                else {
                    return false;
                };
                self.height_cm = 30;
                self.width_cm = width;
            }
        }
        true
    }
}

#[repr(C)]
pub struct Range {
    pub max_hfreq_khz: u16,
    pub max_pclk_mhz: u16,
    pub max_tmds_mhz: u16,
    pub max_vrefresh: u8,
    pub scdc: bool,
}

pub struct Timings<'a> {
    pub entries: &'a mut [Timing; 32],
    pub count: u32,
}

impl Timing {
    // Copy the individual fields. An aggregate copy of a 28-byte timing calls
    // the freestanding memcpy, which uses XNU's reserved x18.
    fn update(&mut self, timing: &Self) {
        self.width = timing.width;
        self.height = timing.height;
        self.refresh = timing.refresh;
        self.detail = timing.detail;
        self.flags = timing.flags;
        self.vic = timing.vic;
        self.preferred = timing.preferred;
        self.hdr_peak = timing.hdr_peak;
    }
}

impl Timings<'_> {
    pub fn add_descriptor(
        &mut self,
        timing: &Timing,
        base: Option<&mut Preference>,
        width_mm: u32,
        height_mm: u32,
    ) {
        if let Some(preference) = base {
            let mut descriptor = Timing::default();
            descriptor.update(timing);
            preference.base(&mut descriptor, width_mm, height_mm);
            self.add(&descriptor);
        } else {
            self.add(timing);
        }
    }

    fn add(&mut self, timing: &Timing) {
        if !timing.mode().fits_output()
            || !(23_000..=240_000).contains(&timing.refresh)
            || timing.detail.pclk_hz > 600_000_000
        {
            return;
        }
        for current in self.entries.iter_mut().take(self.count as usize) {
            if current.mode() != timing.mode() || current.refresh.abs_diff(timing.refresh) >= 300 {
                continue;
            }
            if timing.flags & HAS_DTD != 0 && current.flags & HAS_DTD == 0 {
                let preferred = current.preferred || timing.preferred;
                let vic = if timing.vic != 0 {
                    timing.vic
                } else {
                    current.vic
                };
                current.update(timing);
                current.vic = vic;
                current.preferred = preferred;
                if preferred {
                    current.flags |= PREFERRED;
                }
            } else {
                if current.vic == 0 {
                    current.vic = timing.vic;
                }
                if timing.preferred && !current.preferred {
                    current.refresh = timing.refresh;
                    current.preferred = true;
                    current.flags |= PREFERRED;
                }
            }
            return;
        }
        if let Some(slot) = self.entries.get_mut(self.count as usize) {
            slot.update(timing);
            self.count += 1;
        }
    }

    pub fn add_standard(&mut self, width: u32, height: u32, refresh: u32, preferred: bool) {
        let mut timing = cvt_rb(width, height, refresh.wrapping_add(500) / 1000);
        timing.refresh = refresh;
        timing.preferred = preferred;
        if preferred {
            timing.flags |= PREFERRED;
        }
        self.add(&timing);
    }

    pub fn add_vic(&mut self, code: u8) {
        if let Some(timing) = CEA.iter().find(|timing| timing.vic == code) {
            self.add(timing);
        }
    }

    pub fn high_rates(&mut self, range: Range) {
        if range.max_vrefresh < 75 {
            return;
        }
        let mut link_mhz = if range.scdc { 600 } else { 340 };
        if range.max_tmds_mhz != 0 {
            link_mhz = link_mhz.min(range.max_tmds_mhz);
        }
        if range.max_pclk_mhz >= 150 {
            link_mhz = link_mhz.min(range.max_pclk_mhz);
        }
        let max_pclk = u32::from(link_mhz) * 1_000_000;
        let max_hfreq = if range.max_hfreq_khz >= 60 {
            u32::from(range.max_hfreq_khz) * 1000
        } else {
            255_000
        };
        // Only the first eight advertised timings seed synthesis. Newly
        // appended timings must never extend this loop.
        for index in 0..self.count.min(8) {
            let mode = self.entries[index as usize].mode();
            if mode.width < 1280 || mode.height < 720 {
                continue;
            }
            for hz in [120, 100, 75] {
                if hz > range.max_vrefresh {
                    continue;
                }
                let timing = cvt_rb(mode.width, mode.height, hz.into());
                let h_total = mode.width + u32::from(timing.detail.h_blank);
                let hfreq = timing.detail.pclk_hz.checked_div(h_total).unwrap_or(0);
                if timing.detail.pclk_hz <= max_pclk && hfreq <= max_hfreq {
                    self.add(&timing);
                }
            }
        }
    }
}

// VESA CVT reduced blanking, +HSync and -VSync. Keep the 460 us minimum
// blanking interval and round the pixel clock down to a 250 kHz step.
// Inline the builder to avoid copying the result with the kernel's memcpy.
#[inline]
pub fn cvt_rb(width: u32, height: u32, hz: u32) -> Timing {
    let hz = if hz < 24 { 60 } else { hz };
    let v_sw = if width.wrapping_mul(3) == height.wrapping_mul(4) {
        4
    } else if width.wrapping_mul(10) == height.wrapping_mul(16) {
        6
    } else if width.wrapping_mul(9) == height.wrapping_mul(16) {
        5
    } else {
        10
    };
    let frame_ns = 1_000_000_000 / u64::from(hz);
    let active_ns = if frame_ns > 460_000 {
        frame_ns - 460_000
    } else {
        frame_ns / 2
    };
    // Supported rates always leave at least one nanosecond. Keep the
    // compiler's division panic path out of the freestanding image.
    let v_blank = (460_000 * u64::from(height)).div_ceil(active_ns.max(1)) as u32;
    let v_blank = v_blank.max(3 + v_sw + 6);
    let h_total = width.wrapping_add(160);
    let v_total = height.wrapping_add(v_blank);
    let total = u64::from(h_total) * u64::from(v_total);
    let raw_clock = total.wrapping_mul(u64::from(hz));
    let pclk_hz = (raw_clock / 250_000 * 250_000) as u32;
    let refresh = (u64::from(pclk_hz) * 1000)
        .checked_div(total)
        .map_or_else(|| hz.wrapping_mul(1000), |rate| rate as u32);
    Timing {
        width: width as u16,
        height: height as u16,
        refresh,
        detail: Detail {
            h_blank: 160,
            h_fp: 48,
            h_sw: 32,
            v_blank: v_blank as u16,
            v_fp: 3,
            v_sw: v_sw as u16,
            pclk_hz,
        },
        flags: HAS_DTD | H_POS,
        ..Timing::default()
    }
}

const fn vic(
    code: u8,
    [width, h_fp, h_sw, h_bp]: [u16; 4],
    [height, v_fp, v_sw, v_bp]: [u16; 4],
    clock_khz: u32,
    flags: u8,
) -> Timing {
    let h_blank = h_fp + h_sw + h_bp;
    let v_blank = v_fp + v_sw + v_bp;
    let pclk_hz = clock_khz * 1000;
    let total = (width + h_blank) as u64 * (height + v_blank) as u64;
    Timing {
        width,
        height,
        refresh: (pclk_hz as u64 * 1000 / total) as u32,
        detail: Detail {
            h_blank,
            h_fp,
            h_sw,
            v_blank,
            v_fp,
            v_sw,
            pclk_hz,
        },
        flags,
        vic: code,
        preferred: false,
        hdr_peak: 0,
    }
}

// CEA-861-G progressive timings from vc_mailbox.cpp. Each axis lists the
// active pixels or lines, front porch, sync width and back porch.
const POSITIVE: u8 = HAS_DTD | H_POS | V_POS;
#[rustfmt::skip]
const CEA: &[Timing] = &[
    vic(  1, [ 640,   16, 96,  48], [ 480, 10,  2,  33],  25175, HAS_DTD),
    vic(  2, [ 720,   16, 62,  60], [ 480,  9,  6,  30],  27000, HAS_DTD),
    vic(  3, [ 720,   16, 62,  60], [ 480,  9,  6,  30],  27000, HAS_DTD),
    vic(  4, [1280,  110, 40, 220], [ 720,  5,  5,  20],  74250, POSITIVE),
    vic( 16, [1920,   88, 44, 148], [1080,  4,  5,  36], 148500, POSITIVE),
    vic( 17, [ 720,   12, 64,  68], [ 576,  5,  5,  39],  27000, HAS_DTD),
    vic( 18, [ 720,   12, 64,  68], [ 576,  5,  5,  39],  27000, HAS_DTD),
    vic( 19, [1280,  440, 40, 220], [ 720,  5,  5,  20],  74250, POSITIVE),
    vic( 31, [1920,  528, 44, 148], [1080,  4,  5,  36], 148500, POSITIVE),
    vic( 32, [1920,  638, 44, 148], [1080,  4,  5,  36],  74250, POSITIVE),
    vic( 33, [1920,  528, 44, 148], [1080,  4,  5,  36],  74250, POSITIVE),
    vic( 34, [1920,   88, 44, 148], [1080,  4,  5,  36],  74250, POSITIVE),
    vic( 41, [1280,  440, 40, 220], [ 720,  5,  5,  20], 148500, POSITIVE),
    vic( 47, [1280,  110, 40, 220], [ 720,  5,  5,  20], 148500, POSITIVE),
    vic( 63, [1920,   88, 44, 148], [1080,  4,  5,  36], 297000, POSITIVE),
    vic( 64, [1920,  528, 44, 148], [1080,  4,  5,  36], 297000, POSITIVE),
    vic( 89, [2560,  548, 44, 148], [1080,  4,  5,  36], 185625, POSITIVE),
    vic( 90, [2560,  248, 44, 148], [1080,  4,  5,  11], 198000, POSITIVE),
    vic( 91, [2560,  218, 44, 148], [1080,  4,  5, 161], 371250, POSITIVE),
    vic( 92, [2560,  548, 44, 148], [1080,  4,  5, 161], 495000, POSITIVE),
    vic( 93, [3840, 1276, 88, 296], [2160,  8, 10,  72], 297000, POSITIVE),
    vic( 94, [3840, 1056, 88, 296], [2160,  8, 10,  72], 297000, POSITIVE),
    vic( 95, [3840,  176, 88, 296], [2160,  8, 10,  72], 297000, POSITIVE),
    vic( 96, [3840, 1056, 88, 296], [2160,  8, 10,  72], 594000, POSITIVE),
    vic( 97, [3840,  176, 88, 296], [2160,  8, 10,  72], 594000, POSITIVE),
    vic( 98, [4096, 1020, 88, 296], [2160,  8, 10,  72], 297000, POSITIVE),
    vic( 99, [4096,  968, 88, 128], [2160,  8, 10,  72], 297000, POSITIVE),
    vic(100, [4096,   88, 88, 128], [2160,  8, 10,  72], 297000, POSITIVE),
    vic(101, [4096,  968, 88, 128], [2160,  8, 10,  72], 594000, POSITIVE),
    vic(102, [4096,   88, 88, 128], [2160,  8, 10,  72], 594000, POSITIVE),
];
