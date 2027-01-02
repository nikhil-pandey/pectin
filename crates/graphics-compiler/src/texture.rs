//! Metal sampler keys, hardware bindings and fragment specialization.
#![forbid(unsafe_code)]

use core::mem::offset_of;

pub mod format;
mod imageblock;
#[cfg(test)]
mod parity;
mod sampling;
mod texel;
pub(crate) mod tmu;

const ONE_D: u8 = 1;
pub(crate) const THREE_D: u8 = 3;
const CUBE: u8 = 4;

pub(crate) mod access;
pub use access::SLOTS;
pub(crate) const INLINE: usize = 8;
const LOD_TOP: u16 = 0xfff;
const IDENTITY: u32 = 0x0504_0302;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Sampler {
    pub(crate) valid: u8,
    min_linear: u8,
    mag_linear: u8,
    addr_s: u8,
    addr_t: u8,
    normalized: u8,
    border: u8,
    mip: u8,
    addr_r: u8,
    compare: u8,
    lod_clamp: u8,
    max_aniso: u8,
    lod_min: f32,
    lod_max: f32,
}

#[cfg(native_mfcs_test)]
impl Sampler {
    pub(crate) fn replay([min, mag, s, t, normalized, border]: [i32; 6]) -> Self {
        Self {
            valid: 1,
            min_linear: min as u8,
            mag_linear: mag as u8,
            addr_s: s as u8,
            addr_t: t as u8,
            normalized: normalized as u8,
            border: border as u8,
            ..Self::default()
        }
    }

    pub(crate) fn capture([min, mag, mip, s, t, normalized, border]: [u32; 7]) -> Self {
        Self {
            valid: 1,
            min_linear: u8::from(min == 1),
            mag_linear: u8::from(mag == 1),
            mip: mip as u8,
            addr_s: s as u8,
            addr_t: t as u8,
            normalized: normalized as u8,
            border: border as u8,
            ..Self::default()
        }
    }

    pub(crate) fn capture_3d(fields: [u32; 7], r: u32) -> Self {
        Self {
            addr_r: r as u8,
            ..Self::capture(fields)
        }
    }

    pub(crate) fn typed(
        [
            min_linear,
            mag_linear,
            mip,
            addr_s,
            addr_t,
            addr_r,
            border,
            compare,
        ]: [u8; 8],
        lod: Option<[f32; 2]>,
        max_aniso: u8,
    ) -> Self {
        let [lod_min, lod_max] = lod.unwrap_or_default();
        Self {
            valid: 1,
            min_linear,
            mag_linear,
            addr_s,
            addr_t,
            normalized: 1,
            border,
            mip,
            addr_r,
            compare,
            lod_clamp: u8::from(lod.is_some()),
            max_aniso,
            lod_min,
            lod_max,
        }
    }

    pub(crate) fn fixture(
        min: bool,
        mag: bool,
        [addr_s, addr_t, addr_r]: [u8; 3],
        normalized: bool,
    ) -> Self {
        Self {
            valid: 1,
            min_linear: min.into(),
            mag_linear: mag.into(),
            addr_s,
            addr_t,
            addr_r,
            normalized: normalized.into(),
            ..Self::default()
        }
    }
}

#[cfg(not(feature = "comparison"))]
impl Sampler {
    pub(crate) fn pixel_copy(&self) -> bool {
        self.valid != 0
            && self.normalized == 0
            && self.min_linear == 0
            && self.mag_linear == 0
            && self.mip == 0
            && self.max_aniso <= 1
            && self.addr_s == self.addr_t
            && matches!(self.addr_s, 0 | 4) // Clamp to edge or zero.
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq)]
pub struct Key {
    used: u8,
    min_linear: u8,
    mag_linear: u8,
    addr_s: u8,
    addr_t: u8,
    normalized: u8,
    border: u8,
    mip: u8,
    addr_r: u8,
    compare: u8,
    aniso: u8,
    pad: u8,
    lod_min: u16,
    lod_max_c: u16,
}

pub(crate) struct StageKey<'a> {
    pub formats: &'a mut [u8; SLOTS],
    pub swizzles: &'a mut [u32; SLOTS],
    pub samplers: &'a mut [Key; SLOTS + INLINE],
}

#[repr(C)]
#[derive(Default)]
pub struct State {
    min_lod: u16,
    max_lod: u16,
    min_linear: u8,
    mag_linear: u8,
    wrap_s: u8,
    wrap_t: u8,
    border: u8,
    mip_filter: u8,
    max_aniso: u8,
    swizzle: [u8; 4],
}

// The u4.8 field saturates at 15.996. A negative or NaN clamp selects level zero.
fn quantize(lod: f32) -> u16 {
    ((lod * 256.0 + 0.5) as u16).min(LOD_TOP)
}

impl Key {
    fn min_lod(self) -> f32 {
        f32::from(self.lod_min) / 256.0
    }

    fn max_lod(self) -> f32 {
        u32::from(LOD_TOP).wrapping_sub(self.lod_max_c.into()) as f32 / 256.0
    }

    fn with_lod(mut self, lo: f32, hi: f32, aniso: u8) -> Self {
        // Metal applies min then max. The inverted upper bound makes a
        // zero-initialized key Metal's default range.
        let high = quantize(hi);
        self.lod_min = quantize(lo).min(high);
        self.lod_max_c = LOD_TOP - high;
        self.aniso = if aniso <= 1 { 0 } else { aniso.min(16) };
        self
    }

    pub fn bound(sampler: Sampler) -> Self {
        if sampler.valid == 0 {
            // Render stages permit an unbound sampler. Compute rejects it
            // before constructing a key.
            return Self {
                used: 1,
                normalized: 1,
                ..Self::default()
            };
        }
        let mut key = Self {
            used: 1,
            min_linear: sampler.min_linear,
            mag_linear: sampler.mag_linear,
            addr_s: sampler.addr_s,
            addr_t: sampler.addr_t,
            normalized: sampler.normalized,
            border: sampler.border,
            mip: sampler.mip,
            addr_r: sampler.addr_r,
            compare: sampler.compare,
            ..Self::default()
        };
        if sampler.lod_clamp != 0 {
            key = key.with_lod(sampler.lod_min, sampler.lod_max, sampler.max_aniso);
        } else {
            key = key.with_lod(0.0, 1e9, sampler.max_aniso);
        }
        key
    }

    // AIR constexpr sampler packing measured with the host Metal compiler.
    // The native adapter converts the two half floats with Mesa.
    pub fn inline(bits: u64, lo: f32, hi: f32) -> Self {
        const ADDRESS: [u8; 8] = [4, 0, 2, 3, 5, 1, 0, 0];
        // AIR compare_func to MTLCompareFunction, including default 8 (never).
        const COMPARE: [u8; 16] = [0, 1, 3, 4, 6, 2, 5, 7, 0, 0, 0, 0, 0, 0, 0, 0];
        Self {
            used: 1,
            addr_s: ADDRESS[(bits & 7) as usize],
            addr_t: ADDRESS[((bits >> 3) & 7) as usize],
            addr_r: ADDRESS[((bits >> 6) & 7) as usize],
            mag_linear: ((bits >> 9) & 1) as u8,
            min_linear: ((bits >> 11) & 1) as u8,
            mip: ((bits >> 13) & 3) as u8,
            normalized: u8::from(bits & (1 << 15) == 0),
            compare: COMPARE[((bits >> 16) & 15) as usize],
            border: ((bits >> 56) & 3) as u8,
            ..Self::default()
        }
        .with_lod(lo, hi, ((bits >> 20) & 15) as u8 + 1)
    }

    pub fn state(self, present: bool, channels: [u8; 4], swizzle: u32) -> State {
        // V3D 7.1 SAMPLER_STATE wrap modes in MTLSamplerAddressMode order.
        let wrap = |address: u8| {
            [1, 4, 0, 2, 3, 3]
                .get(usize::from(address))
                .copied()
                .unwrap_or(1)
        };
        let key = if present {
            self
        } else {
            Self {
                mip: 1,
                ..Self::default()
            }
        };
        let border = if (key.addr_s == 5 || key.addr_t == 5) && key.border < 3 {
            key.border
        } else {
            0
        };
        State {
            min_lod: key.lod_min,
            max_lod: LOD_TOP.wrapping_sub(key.lod_max_c),
            min_linear: key.min_linear,
            mag_linear: key.mag_linear,
            wrap_s: wrap(key.addr_s),
            wrap_t: wrap(key.addr_t),
            border,
            mip_filter: if key.mip < 3 { key.mip } else { 0 },
            max_aniso: key.aniso,
            swizzle: if swizzle == 0 {
                channels
            } else {
                swizzle.to_le_bytes().map(|s| match s {
                    2..=5 => channels[usize::from(s - 2)],
                    constant => constant,
                })
            },
        }
    }
}

pub fn normalize(swizzle: u32) -> u32 {
    if swizzle == IDENTITY {
        0
    } else if swizzle.to_le_bytes().iter().any(|&s| s > 5) {
        u32::MAX
    } else {
        swizzle
    }
}

// The shader only needs the return class of a TMU-only texture. Its actual
// format, swizzle and addressing are supplied when the command is encoded.
pub fn canonicalize(
    textures: &mut [u8; SLOTS],
    swizzles: &mut [u32; SLOTS],
    samplers: &mut [Key; SLOTS],
    texture_mask: u32,
    sampler_mask: u32,
    texture_samplers: &[u32; SLOTS],
    raster_mask: u32,
) {
    let Some(half) = format::lookup(115) else {
        return;
    };
    let mut memory_samplers = 0;
    for (t, texture) in textures.iter_mut().enumerate() {
        if texture_mask & (1 << t) == 0 || *texture == 0 {
            continue;
        }
        let Some(format) = format::from_key(*texture) else {
            continue;
        };
        let linear = samplers.iter().enumerate().any(|(s, sampler)| {
            texture_samplers[t] & (1 << s) != 0
                && (sampler.min_linear != 0 || sampler.mag_linear != 0)
        });
        // A float32 texture can't use TMU filtering. A sampler shared with
        // any memory read must retain its complete state in the variant.
        if raster_mask & (1 << t) != 0
            || format.tmu == format::UNSUPPORTED
            || (format.wide != 0 && linear)
        {
            memory_samplers |= texture_samplers[t];
        } else {
            swizzles[t] = 0;
            if format.wide == 0 {
                *texture = half.key;
            }
        }
    }
    for (s, key) in samplers.iter_mut().enumerate() {
        if sampler_mask & !memory_samplers & (1 << s) != 0 {
            // Filtering controls subtexel rounding. Explicit LODs also use
            // the mip filter and clamps to determine the sampled texel size.
            *key = Key {
                used: key.used,
                normalized: key.normalized,
                min_linear: key.min_linear,
                mag_linear: key.mag_linear,
                mip: key.mip,
                lod_min: key.lod_min,
                lod_max_c: key.lod_max_c,
                ..Key::default()
            };
        }
    }
}

const _: () = {
    assert!(size_of::<Sampler>() == 20 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, valid) == 0 && offset_of!(Sampler, min_linear) == 1);
    assert!(offset_of!(Sampler, mag_linear) == 2 && offset_of!(Sampler, addr_s) == 3);
    assert!(offset_of!(Sampler, addr_t) == 4 && offset_of!(Sampler, normalized) == 5);
    assert!(offset_of!(Sampler, border) == 6 && offset_of!(Sampler, mip) == 7);
    assert!(offset_of!(Sampler, addr_r) == 8 && offset_of!(Sampler, compare) == 9);
    assert!(offset_of!(Sampler, lod_clamp) == 10 && offset_of!(Sampler, max_aniso) == 11);
    assert!(offset_of!(Sampler, lod_min) == 12 && offset_of!(Sampler, lod_max) == 16);
    assert!(size_of::<Key>() == 16 && align_of::<Key>() == 2);
    assert!(offset_of!(Key, used) == 0 && offset_of!(Key, min_linear) == 1);
    assert!(offset_of!(Key, mag_linear) == 2 && offset_of!(Key, addr_s) == 3);
    assert!(offset_of!(Key, addr_t) == 4 && offset_of!(Key, normalized) == 5);
    assert!(offset_of!(Key, border) == 6 && offset_of!(Key, mip) == 7);
    assert!(offset_of!(Key, addr_r) == 8 && offset_of!(Key, compare) == 9);
    assert!(offset_of!(Key, aniso) == 10 && offset_of!(Key, pad) == 11);
    assert!(offset_of!(Key, lod_min) == 12 && offset_of!(Key, lod_max_c) == 14);
    assert!(size_of::<State>() == 16 && align_of::<State>() == 2);
    assert!(offset_of!(State, min_lod) == 0 && offset_of!(State, max_lod) == 2);
    assert!(offset_of!(State, min_linear) == 4 && offset_of!(State, mag_linear) == 5);
    assert!(offset_of!(State, wrap_s) == 6 && offset_of!(State, wrap_t) == 7);
    assert!(offset_of!(State, border) == 8 && offset_of!(State, mip_filter) == 9);
    assert!(offset_of!(State, max_aniso) == 10 && offset_of!(State, swizzle) == 11);
};
