//! Desktop pass reuse and solid layers from desktop_gpu.h and device.m at ae766158.
#![forbid(unsafe_code)]

use crate::bitmap::Clip;
use crate::fixed_pass::Target;
use crate::layer::Layer;

#[repr(C)]
pub(crate) struct Current {
    pub target: Target,
    pub dependencies: u32,
    pub draws: u32,
    pub active: bool,
}

#[repr(u32)]
pub(crate) enum Step {
    Skip,
    Reject,
    Start,
    Restart,
    Append,
}

#[repr(C)]
pub(crate) struct Plan {
    pub window: [u32; 4],
    pub alpha: u32,
    pub step: Step,
    pub load: bool,
    pub blend: bool,
}

impl Current {
    pub fn plan(&self, output: Target, area: Layer, clip: Clip, source: u32, offset: u32) -> Plan {
        let mut plan = Plan {
            window: [0; 4],
            alpha: 0,
            step: Step::Skip,
            load: false,
            blend: false,
        };
        // A fully clipped layer succeeds even when its GPU bindings are absent.
        let right = clip.right.min(output.width);
        let bottom = clip.bottom.min(output.height);
        if clip.left >= right || clip.top >= bottom {
            return plan;
        }
        if output.address == 0 || source == 0 {
            plan.step = Step::Reject;
            return plan;
        }
        let full = area.x == 0
            && area.y == 0
            && area.width == output.width
            && area.height == output.height
            && clip.left == 0
            && clip.top == 0
            && right == output.width
            && bottom == output.height;
        plan.window = [clip.left, clip.top, right - clip.left, bottom - clip.top].map(|v| v as u32);
        if offset != 0 {
            plan.alpha = source.wrapping_add(offset);
        }
        plan.load = !full;
        // A new pass resets the draw counter. Only a reused pass can
        // require blending a full-screen quad over preceding draws.
        plan.step = if !self.active {
            Step::Start
        } else if self.dependencies >= 24 || !self.target.same_storage(&output) {
            Step::Restart
        } else {
            Step::Append
        };
        plan.blend = !full || (matches!(plan.step, Step::Append) && self.draws != 0);
        plan
    }
}

#[repr(C)]
pub(crate) struct Solid {
    pub area: Layer,
    pub rgba: [f32; 4],
}

pub(crate) fn solid(area: Layer, clip: Clip, bgra: u32) -> Solid {
    let x = area.x.max(clip.left);
    let y = area.y.max(clip.top);
    // The native selector adds unsigned coordinates before applying the clip.
    let right = area.x.wrapping_add(area.width).min(clip.right);
    let bottom = area.y.wrapping_add(area.height).min(clip.bottom);
    let [b, g, r, a] = bgra.to_le_bytes();
    Solid {
        area: Layer {
            x,
            y,
            width: right.saturating_sub(x),
            height: bottom.saturating_sub(y),
        },
        rgba: [r, g, b, a].map(|channel| f32::from(channel) / 255.0),
    }
}
