//! Boot framebuffer bounds and the timing table published by display_bcm2712.cpp.
use crate::link;

pub mod edid;
pub mod firmware;
pub mod hvs;
pub mod reconnect;
pub mod selection;

const HAS_DTD: u8 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
}

impl Mode {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub fn valid(self) -> bool {
        self.width <= 3840 && self.fits_output()
    }

    fn fits_output(self) -> bool {
        (640..=4096).contains(&self.width) && (480..=2160).contains(&self.height)
    }
}

pub fn boot_mode(bytes: &[u8; 32]) -> Mode {
    fn decimal(input: &mut &[u8]) -> u32 {
        let mut number = 0u32;
        while let [digit @ b'0'..=b'9', rest @ ..] = *input {
            number = number
                .wrapping_mul(10)
                .wrapping_add(u32::from(digit - b'0'));
            *input = rest;
        }
        number
    }

    let mut input = bytes.as_slice();
    let width = decimal(&mut input);
    if let [b'x' | b'X', height @ ..] = input {
        let mut height = height;
        let mode = Mode::new(width, decimal(&mut height));
        if mode.valid() {
            return mode;
        }
    }
    Mode::default()
}

#[repr(C)]
pub struct Settings {
    pub mode: Mode,
    pub depth: u32,
    pub pitch: u32,
    pub virtual_size: Mode,
}

#[repr(C)]
pub struct Plane {
    pub address: u64,
    pub mode: Mode,
    pub pitch: u32,
}

// Firmware may leave the HVS pitch field zero. The returned scanout uses
// the validated firmware pitch in either case. Keep the output untouched on failure.
// Build in place to avoid the freestanding memcpy that clobbers XNU's x18.
#[inline(always)]
pub fn firmware_scanout(
    settings: &Settings,
    plane: &Plane,
    page_size: u32,
) -> Option<crate::scanout::direct::Framebuffer> {
    const LIMIT: u64 = 0x4000_0000;
    let mask = u64::from(page_size).wrapping_sub(1);
    if !settings.mode.fits_output()
        || settings.depth != 32
        || settings.virtual_size != settings.mode
        || plane.mode != settings.mode
        || settings.pitch < settings.mode.width * 4
        || settings.pitch > 0x1ffff
        || settings.pitch & 3 != 0
        || (plane.pitch != 0 && plane.pitch != settings.pitch)
        || plane.address == 0
        || plane.address >= LIMIT
        || plane.address & mask != 0
    {
        return None;
    }
    let size = settings.pitch * settings.mode.height;
    let mapped = (u64::from(size) + mask) & !mask;
    if mapped > LIMIT - plane.address {
        return None;
    }
    Some(crate::scanout::direct::Framebuffer {
        physical: plane.address,
        width: settings.mode.width,
        height: settings.mode.height,
        stride: settings.pitch,
        size,
        hdr_white: 0,
    })
}

pub fn disjoint(a: u64, a_size: u32, b: u64, b_size: u32, page_size: u32) -> bool {
    let mask = u64::from(page_size).wrapping_sub(1);
    let end =
        |addr: u64, bytes: u32| addr.wrapping_add(u64::from(bytes)).wrapping_add(mask) & !mask;
    end(a, a_size) <= b || end(b, b_size) <= a
}

pub fn dpi(width: u32, centimeters: u32) -> u32 {
    if let Some(value) = width
        .wrapping_mul(254)
        .checked_div(centimeters.wrapping_mul(100))
        && (48..=320).contains(&value)
    {
        return value;
    }
    96
}

pub fn float_bits(value: u32) -> u32 {
    if value == 0 {
        return 0;
    }
    let msb = 31 - value.leading_zeros();
    let mantissa = if msb > 23 {
        value >> (msb - 23)
    } else {
        value << (23 - msb)
    };
    (msb + 127) << 23 | (mantissa & 0x7fffff)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Detail {
    pub h_blank: u16,
    pub h_fp: u16,
    pub h_sw: u16,
    pub v_blank: u16,
    pub v_fp: u16,
    pub v_sw: u16,
    pub pclk_hz: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Timing {
    pub width: u16,
    pub height: u16,
    pub refresh: u32,
    pub detail: Detail,
    pub flags: u8,
    pub vic: u8,
    pub preferred: bool,
    pub hdr_peak: u8,
}

impl Timing {
    pub fn h_positive(&self) -> bool {
        self.flags & edid::H_POS != 0
    }

    pub fn v_positive(&self) -> bool {
        self.flags & edid::V_POS != 0
    }

    fn mode(&self) -> Mode {
        Mode::new(self.width.into(), self.height.into())
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Entry {
    pub id: u32,
    pub mode: Mode,
    pub refresh: u32,
    pub detail: Detail,
    pub flags: u8,
    pub vic: u8,
    pub preferred: bool,
}

#[repr(C)]
pub struct Limits {
    pub base: u32,
    pub max_tmds: u16,
    pub has_edid: bool,
    pub scdc: bool,
}

impl Limits {
    fn permits(&self, timing: &Timing) -> bool {
        !self.has_edid
            || timing.detail.pclk_hz == 0
            || link::permits(timing.detail.pclk_hz, self.max_tmds.into(), self.scdc)
    }
}

pub struct Table<'a> {
    pub entries: &'a mut [Entry; 32],
    pub count: usize,
    pub limits: Limits,
}

impl Table<'_> {
    pub fn add(&mut self, mode: Mode, refresh: u32, preferred: bool, timing: Option<&Timing>) {
        if !mode.fits_output() {
            return;
        }
        if !preferred
            && let Some(t) = timing
            && t.detail.pclk_hz != 0
        {
            let d = t.detail;
            if t.flags & HAS_DTD != 0 && !link::fits_vertical(t.height, d.v_blank, d.v_fp, d.v_sw) {
                return;
            }
            if !self.limits.permits(t) {
                return;
            }
        }
        let refresh = if (23000..=240000).contains(&refresh) {
            refresh
        } else {
            60000
        };
        if self
            .entries
            .iter()
            .take(self.count)
            .any(|entry| entry.mode == mode && entry.refresh.abs_diff(refresh) < 300)
        {
            return;
        }
        let Some(entry) = self.entries.get_mut(self.count) else {
            return;
        };
        entry.id = self.limits.base.wrapping_add(self.count as u32);
        entry.mode = mode;
        entry.refresh = refresh;
        entry.preferred = preferred;
        if let Some(t) = timing.filter(|t| t.flags & HAS_DTD != 0) {
            entry.detail = t.detail;
            entry.flags = t.flags;
            entry.vic = t.vic;
        } else {
            entry.detail = Detail::default();
            entry.flags = 0;
            entry.vic = 0;
        }
        self.count += 1;
    }

    pub fn build(
        &mut self,
        output: Mode,
        fixed: bool,
        active: Option<&Timing>,
        preferred: Mode,
        preferred_refresh: u32,
        timings: &[Timing],
    ) {
        let mut refresh = 60000;
        let mut native = active.filter(|t| t.mode() == output && t.detail.pclk_hz != 0);
        if let Some(t) = native {
            refresh = t.refresh;
        } else if self.limits.has_edid {
            if preferred == output && preferred_refresh >= 23000 {
                refresh = preferred_refresh;
            }
            native = timings
                .iter()
                .find(|t| t.mode() == output && self.limits.permits(t));
            if let Some(t) = native
                && t.refresh >= 23000
            {
                refresh = t.refresh;
            }
        }
        self.add(output, refresh, true, native);
        if fixed {
            return;
        }
        if self.limits.has_edid && !timings.is_empty() {
            for t in timings {
                self.add(t.mode(), t.refresh, false, Some(t));
            }
        } else {
            for (width, height) in [(1920, 1080), (1600, 900), (1280, 720), (1024, 768)] {
                if width <= output.width && height <= output.height {
                    self.add(Mode::new(width, height), 60000, false, None);
                }
            }
        }
    }
}
