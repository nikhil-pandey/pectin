//! WindowServer fragment shorthands and stage selection from mfws.h.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub const COLOR: i32 = 0;
pub const IMG: i32 = 1;
pub const MUA: i32 = 2;
pub const M1A: i32 = 3;
pub const SHADOW: i32 = 4;
pub const PNC: i32 = 5;
pub const BDS: i32 = 6;
pub const GLASS: i32 = 7;
pub const BVC: i32 = 8;
pub const VCM: i32 = 9;
pub const LRP: i32 = 10;
pub const ADD: i32 = 11;
pub const SPL: i32 = 12;
pub const S1A: i32 = 13;
pub const BLUR: i32 = 14;
pub const VBLUR: i32 = 15;
pub const SDF_OUT: i32 = 16;
pub const SDF_RIM: i32 = 17;
pub const SDF_DKF: i32 = 18;
pub const COPY_CLAMP: i32 = 19;
pub const GLASS_TEX: i32 = 20;
pub const CS_CAP_DS: i32 = 21;
pub const CS_BLUR: i32 = 22;
pub const HDR_BACKDROP_QUARTER: i32 = 23;
pub const TEX: i32 = 0;
pub const XRG: i32 = 1;
pub const AAAA: i32 = 2;
pub const RRRR: i32 = 3;
pub const RRRG: i32 = 4;
pub const BLACK: i32 = 5;
pub const WHITE: i32 = 6;
pub const ZERO: i32 = 7;
pub const CIR: i32 = 8;
pub const SQR: i32 = 9;
pub const DST: i32 = 10;
pub const RRG: i32 = 11;
pub const RSD: i32 = 12;
pub const GGGG: i32 = 13;
pub const BBBB: i32 = 14;
pub const INV: i32 = 15;
pub const AAA1: i32 = 16;
pub const RRR1: i32 = 17;
pub const REF: i32 = 18;
pub const DFR: i32 = 19;
pub const DFA: i32 = 20;
pub const SXR: i32 = 21;
pub const SAR: i32 = 22;
pub const ARA: i32 = 23;
pub const ARX: i32 = 24;
const INPUT_COUNT: i32 = 25;
pub const TF_MIX: i32 = 4;
pub const TF_CMA: i32 = 6;
pub const TF_CM4: i32 = 8;

pub(crate) struct Inputs {
    pub op: i32,
    pub kinds: [i32; 2],
    pub count: usize,
}

pub(crate) fn textured(kind: i32) -> bool {
    matches!(kind, TEX..=RRRG | GGGG..=RRR1 | DFR..=ARX)
}

pub fn normalise(
    fs: i32,
    op: i32,
    inputs: [i32; 2],
    texfn: i32,
    taps: i32,
    symmetry: i32,
) -> Option<Inputs> {
    let (op, mut inputs) = match fs {
        0 if (COLOR..=HDR_BACKDROP_QUARTER).contains(&op) => (op, inputs),
        1 => (COLOR, [0, 0]),
        2 => (IMG, [TEX, 0]),
        3 => (IMG, [AAAA, 0]),
        4 => (MUA, [TEX, AAAA]),
        5 => (SHADOW, [TEX, 0]),
        _ => return None,
    };
    if !(0..=TF_CM4).contains(&texfn) || (texfn != 0 && op != IMG) {
        return None;
    }
    match op {
        BLUR => {
            if !(1..=8).contains(&taps) || !(0..=2).contains(&symmetry) {
                return None;
            }
            inputs[0] = TEX;
        }
        VBLUR => {
            if !matches!(inputs[1], TEX | WHITE) {
                return None;
            }
            inputs[0] = TEX;
        }
        COPY_CLAMP | CS_CAP_DS | CS_BLUR | HDR_BACKDROP_QUARTER => inputs[0] = TEX,
        GLASS_TEX => {
            if !matches!(inputs[0], TEX | WHITE) {
                return None;
            }
            inputs[1] = TEX;
        }
        _ => {}
    }
    let count = match op {
        COLOR | GLASS => 0,
        MUA | M1A | PNC | BDS | BVC | LRP | ADD | VBLUR | GLASS_TEX => 2,
        IMG if texfn == TF_CMA => 0,
        IMG if texfn == TF_MIX => 2,
        _ => 1,
    };
    inputs[count..].fill(0);
    inputs
        .iter()
        .all(|i| (0..INPUT_COUNT).contains(i))
        .then_some(Inputs {
            op,
            kinds: inputs,
            count,
        })
}

#[repr(C)]
pub struct Stages {
    pub(crate) op: i32,
    pub(crate) inputs: [i32; 2],
    pub(crate) count: i32,
    pub(crate) used: [bool; 2],
    pub(crate) formats: [i32; 2],
}

impl Stages {
    pub(crate) fn textures(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        self.slots()
            .take_while(|&slot| (slot as i32) < self.count)
            .map(|slot| (slot, self.formats[slot]))
    }

    pub(crate) fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..2).filter(|&slot| self.used[slot])
    }

    pub(crate) fn resolve(
        inputs: Inputs,
        texture: impl Fn(usize) -> (i32, u32),
        blend: impl FnOnce() -> i32,
    ) -> Option<Self> {
        use crate::compositor::{BGRA8, R8};
        let mut stages = Self {
            op: inputs.op,
            inputs: inputs.kinds,
            count: 0,
            used: [false; 2],
            formats: [0; 2],
        };
        for slot in 0..inputs.count {
            if textured(inputs.kinds[slot]) {
                let (format, bpp) = texture(slot);
                stages.count = slot as i32 + 1;
                stages.used[slot] = true;
                // Older clients use one byte per pixel with the default format.
                stages.formats[slot] = if format == BGRA8 && bpp == 1 {
                    R8
                } else {
                    format
                };
            }
        }
        // MFWS_BLEND_NONE through MFWS_BLEND_ADC.
        (0..=8).contains(&blend()).then_some(stages)
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Stages>() == 28 && align_of::<Stages>() == 4);
    assert!(offset_of!(Stages, op) == 0 && offset_of!(Stages, inputs) == 4);
    assert!(offset_of!(Stages, count) == 12 && offset_of!(Stages, used) == 16);
    assert!(offset_of!(Stages, formats) == 20);
};

// Metal blend factors to V3D_BLEND_FACTOR_* from Mesa's v3d_packet.xml.
pub fn factor(value: i32) -> i32 {
    const MAP: [i32; 11] = [0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14];
    MAP.get(value as usize).copied().unwrap_or(-1)
}

pub fn mode(value: i32) -> i32 {
    match value {
        0..=2 => value, // add, subtract, reverse subtract
        _ => -1,
    }
}

pub(crate) const SKIP: i32 = 1;
pub(crate) const DRAW: i32 = 2;

#[derive(Default)]
#[repr(C)]
pub struct Raster {
    pub(crate) status: i32,
    pub(crate) shader_blend: i32,
    pub(crate) hardware_blend: i32,
    pub(crate) custom: i32,
    pub(crate) factors: [i32; 6],
    pub(crate) mask: u32,
    pub(crate) disabled: u32,
    pub(crate) clip: crate::geometry::Rect,
    pub(crate) triangles: u32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Raster>() == 68 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, status) == 0 && offset_of!(Raster, shader_blend) == 4);
    assert!(offset_of!(Raster, hardware_blend) == 8 && offset_of!(Raster, custom) == 12);
    assert!(offset_of!(Raster, factors) == 16 && offset_of!(Raster, mask) == 40);
    assert!(offset_of!(Raster, disabled) == 44 && offset_of!(Raster, clip) == 48);
    assert!(offset_of!(Raster, triangles) == 64);
};

#[repr(C)]
pub struct Draw {
    pub format: i32,
    pub blend: i32,
    pub state: [u8; 6],
    pub mask: u8,
    pub clip: crate::geometry::Rect,
    pub target: [u32; 2],
    pub vertices: u32,
    pub strip: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Draw>() == 48 && align_of::<Draw>() == 4);
    assert!(offset_of!(Draw, format) == 0 && offset_of!(Draw, blend) == 4);
    assert!(offset_of!(Draw, state) == 8 && offset_of!(Draw, mask) == 14);
    assert!(offset_of!(Draw, clip) == 16 && offset_of!(Draw, target) == 32);
    assert!(offset_of!(Draw, vertices) == 40 && offset_of!(Draw, strip) == 44);
};

pub(crate) const STATE: i32 = 2;

impl Draw {
    pub fn raster(&self, triangle_limit: u32) -> Raster {
        use crate::compositor::{RGBA16F, XR10, XR10_1P, XR10_2P};
        const NONE: i32 = 0;
        const SOURCE_OVER: i32 = 1;
        let mut plan = Raster::default();
        if self.blend == STATE
            && self
                .state
                .iter()
                .enumerate()
                .any(|(i, &v)| v > if i % 3 == 2 { 4 } else { 10 })
        {
            return plan;
        }

        let xr = matches!(self.format, XR10 | XR10_1P | XR10_2P);
        // SB_REPLACE through SB_ADC follow the Metal blend order after SB_HW.
        if xr || (self.format == RGBA16F && self.blend != NONE) {
            plan.shader_blend = self.blend + 1;
        } else if self.blend == STATE {
            plan.factors = core::array::from_fn(|i| {
                let v = i32::from(self.state[i]);
                if i % 3 == 2 { mode(v) } else { factor(v) }
            });
            if plan.factors.iter().all(|&f| f >= 0) {
                plan.hardware_blend = 1;
                plan.custom = 1;
            } else {
                plan.shader_blend = STATE + 1; // min and max
            }
        } else if self.blend == SOURCE_OVER {
            plan.hardware_blend = 1;
        } else if self.blend != NONE && self.blend != 6 {
            // SDF union is restricted to RGBA16F during validation.
            plan.shader_blend = self.blend + 1;
        }

        plan.mask = if self.mask == 0 {
            15
        } else {
            u32::from(self.mask & 15)
        };
        let channels = if self.format == XR10 { 14 } else { 15 };
        if plan.mask & channels == 0 {
            plan.status = SKIP;
            return plan;
        }
        if !xr {
            // Metal writes R at bit 3. V3D disables R at bit 0.
            plan.disabled = (!plan.mask).reverse_bits() >> 28;
        }
        plan.clip = crate::geometry::Rect {
            x0: self.clip.x0.max(0),
            y0: self.clip.y0.max(0),
            x1: self.clip.x1.min(self.target[0] as i32),
            y1: self.clip.y1.min(self.target[1] as i32),
        };
        plan.triangles = if self.strip {
            self.vertices.saturating_sub(2)
        } else {
            self.vertices / 3
        };
        if plan.clip.x0 >= plan.clip.x1 || plan.clip.y0 >= plan.clip.y1 || plan.triangles == 0 {
            plan.status = SKIP;
        } else if plan.triangles <= triangle_limit {
            plan.status = DRAW;
        }
        plan
    }
}
