//! UVC frame pacing, conversion and publication from cam_uvc_bridge.cpp at e9b4180.
//! The pump owns the USB requests. Its slot lock is released across the CSI wait
//! and conversion, so only copied settings travel from planning to publication.
#![forbid(unsafe_code)]

use super::{
    FRAME_LINES, Framer,
    descriptors::{FULL, HALF},
    frame_for_index,
};
use crate::image::{self, Adjustments, Controller, Plane, Raw10, Stats};

#[repr(C)]
pub struct Stream {
    pub width: u32,
    pub height: u32,
    pub frame_bytes: u32,
    pub half: bool,
    pub start_capture: bool,
}

/// Registration initializes the controller and framer before publication.
/// A host commit or an uncommitted Bulk IN also installs the returned format.
/// Keep the color bar counter and any live CSI capture across reconfiguration.
pub fn prepare(
    index: u8,
    ready: bool,
    streaming: bool,
    framer: &mut Framer,
    controller: &mut Controller,
    sequence: &mut u64,
    last_us: &mut u64,
) -> Stream {
    let frame = frame_for_index(index);
    *framer = Framer::default();
    controller.reset(FRAME_LINES);
    *sequence = 0;
    *last_us = 0;
    Stream {
        width: frame.width.into(),
        height: frame.height.into(),
        frame_bytes: frame.bytes(),
        half: frame.index == HALF.index,
        start_capture: ready && !streaming,
    }
}

#[repr(u32)]
pub enum Next {
    Stop = 0,
    Wait = 1,
    Produce = 2,
    Continue = 3,
}

impl Framer {
    pub fn next(&self, stop: bool, pending: u32) -> Next {
        if stop {
            Next::Stop
        } else if pending == 0 {
            Next::Wait
        } else if self.offset == 0 {
            Next::Produce
        } else {
            Next::Continue
        }
    }
}

#[repr(u32)]
pub enum Conversion {
    Bars = 0,
    Full = 1,
    Half = 2,
}

#[repr(C)]
pub struct Frame {
    pub deadline_us: u64,
    pub width: u32,
    pub height: u32,
    pub conversion: Conversion,
}

#[repr(C)]
#[derive(Default)]
pub struct Changes {
    pub exposure: u32,
    pub gain: u32,
    pub set_exposure: bool,
    pub set_gain: bool,
}

impl Frame {
    pub fn plan(
        width: u32,
        height: u32,
        half: bool,
        streaming: bool,
        last_us: u64,
        mut now_us: impl FnMut() -> u64,
        sleep_ms: impl FnOnce(u32),
    ) -> Self {
        let width = if width == 0 { FULL.width.into() } else { width };
        let height = if height == 0 {
            FULL.height.into()
        } else {
            height
        };
        let deadline_us = if last_us == 0 {
            now_us().wrapping_add(10_000)
        } else {
            last_us.wrapping_add(33_333)
        };
        if !streaming {
            let now = now_us();
            if now < deadline_us {
                sleep_ms(((deadline_us - now).wrapping_add(999) / 1000) as u32);
            }
        }

        // RAW10 validation requires even dimensions. A matching source must
        // therefore have exactly one or two pixels per output pixel on each
        // axis. Reject plans that cannot meet the 640 x 360 source minimum.
        let scale = if half { 2 } else { 1 };
        let conversion = if !streaming
            || width < u32::from(HALF.width) / scale
            || height < u32::from(HALF.height) / scale
        {
            Conversion::Bars
        } else if half {
            Conversion::Half
        } else {
            Conversion::Full
        };
        Self {
            deadline_us,
            width,
            height,
            conversion,
        }
    }

    pub fn accepts(&self, width: u32, height: u32, sequence: u64, previous: u64) -> bool {
        if sequence == previous {
            return false;
        }
        match self.conversion {
            Conversion::Bars => false,
            Conversion::Full => width == self.width && height == self.height,
            Conversion::Half => width >> 1 == self.width && height >> 1 == self.height,
        }
    }

    pub fn convert(
        &self,
        raw: &impl Raw10,
        width: usize,
        output: Plane<'_>,
        adjust: Adjustments,
        stats: &mut Stats,
    ) -> bool {
        match self.conversion {
            Conversion::Bars => false,
            Conversion::Full => image::yuy2(raw, width, output, adjust, stats).is_some(),
            Conversion::Half => image::half_yuy2(raw, width, output).is_some(),
        }
    }

    pub fn publish(
        &self,
        controller: &mut Controller,
        stats: &Stats,
        sequence: u64,
        last_sequence: &mut u64,
        fallback: &mut u32,
        bars: Option<&mut [u8]>,
    ) -> Changes {
        if let Some(output) = bars {
            *fallback = fallback.wrapping_add(1);
            image::colorbars(output, self.width, *fallback);
            return Changes::default();
        }
        *last_sequence = sequence;
        // Half resolution has no statistics. The controller leaves its
        // four-frame cadence untouched when the sample count is zero.
        let (set_exposure, set_gain) = controller.update(stats, FRAME_LINES);
        Changes {
            exposure: controller.exposure,
            gain: controller.gain,
            set_exposure,
            set_gain,
        }
    }
}

pub fn frame_bytes(active: u32) -> u32 {
    if active == 0 { FULL.bytes() } else { active }
}

pub fn packet_clock(clock_us: u64, sof_us: u64) -> (u32, u16) {
    let clock = clock_us.wrapping_mul(24) as u32;
    let sof = (((sof_us / 125) >> 3) & 0x7ff) as u16;
    (clock, sof)
}
