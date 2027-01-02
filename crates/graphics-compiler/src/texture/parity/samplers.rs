//! AIR and Metal sampler reference from graphics/compiler/mfcs.c at 2bcf1b8.
use crate::texture::{Key, SLOTS, Sampler};
use crate::texture_ffi::parity::{half, inline};

fn quantize(lod: f32) -> u16 {
    if lod.is_nan() || lod <= 0.0 {
        return 0;
    }
    let q = lod * 256.0 + 0.5;
    if q >= 4095.0 { 4095 } else { q as u16 }
}

fn clamp(key: &mut Key, lo: f32, hi: f32, aniso: u8) {
    let high = quantize(hi);
    let low = quantize(lo);
    key.lod_min = if low < high { low } else { high };
    key.lod_max_c = 4095 - high;
    key.aniso = match aniso {
        0 | 1 => 0,
        2..=16 => aniso,
        _ => 16,
    };
}

pub(super) fn bound(s: Sampler) -> Key {
    let mut key = Key {
        used: 1,
        normalized: 1,
        ..Key::default()
    };
    if s.valid != 0 {
        key.min_linear = s.min_linear;
        key.mag_linear = s.mag_linear;
        key.addr_s = s.addr_s;
        key.addr_t = s.addr_t;
        key.normalized = s.normalized;
        key.border = s.border;
        key.mip = s.mip;
        key.addr_r = s.addr_r;
        key.compare = s.compare;
        if s.lod_clamp != 0 {
            clamp(&mut key, s.lod_min, s.lod_max, s.max_aniso);
        } else {
            clamp(&mut key, 0.0, 1e9, s.max_aniso);
        }
    }
    key
}

pub(super) fn decode(bits: u64) -> Key {
    let addresses = [4, 0, 2, 3, 5, 1, 0, 0];
    let compare = [0, 1, 3, 4, 6, 2, 5, 7, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut key = Key {
        used: 1,
        addr_s: addresses[(bits & 7) as usize],
        addr_t: addresses[((bits >> 3) & 7) as usize],
        mag_linear: (bits >> 9) as u8 & 1,
        min_linear: (bits >> 11) as u8 & 1,
        normalized: u8::from((bits >> 15) & 1 == 0),
        border: (bits >> 56) as u8 & 3,
        addr_r: addresses[((bits >> 6) & 7) as usize],
        compare: compare[((bits >> 16) & 15) as usize],
        mip: (bits >> 13) as u8 & 3,
        ..Key::default()
    };
    clamp(
        &mut key,
        half((bits >> 24) as u16),
        half((bits >> 40) as u16),
        ((bits >> 20) as u8 & 15) + 1,
    );
    key
}

pub(super) fn normalize(swizzle: u32) -> u32 {
    if swizzle == 0 || swizzle == 0x0504_0302 {
        return 0;
    }
    for channel in 0..4 {
        if (swizzle >> (8 * channel)) & 255 > 5 {
            return u32::MAX;
        }
    }
    swizzle
}

pub(super) fn binding(sampler: Option<Key>, channels: [u8; 4], app: u32) {
    let wrap = |value| match value {
        1 => 4,
        2 => 0,
        3 => 2,
        4 | 5 => 3,
        _ => 1,
    };
    let key = sampler.unwrap_or_default();
    let state = key.state(sampler.is_some(), channels, app);
    let border = if (key.addr_s == 5 || key.addr_t == 5) && key.border < 3 {
        key.border
    } else {
        0
    };
    let mip = match sampler {
        None => 1,
        Some(s) if s.mip < 3 => s.mip,
        _ => 0,
    };
    let mut swizzle = channels;
    if app != 0 {
        for (index, byte) in swizzle.iter_mut().enumerate() {
            let s = (app >> (index * 8)) as u8;
            *byte = if s < 2 {
                s
            } else {
                channels[usize::from(s - 2)]
            };
        }
    }
    assert_eq!(
        (state.min_linear, state.mag_linear),
        (key.min_linear, key.mag_linear)
    );
    assert_eq!(
        (state.wrap_s, state.wrap_t),
        (wrap(key.addr_s), wrap(key.addr_t))
    );
    assert_eq!(state.border, border);
    assert_eq!((state.mip_filter, state.max_aniso), (mip, key.aniso));
    assert_eq!(
        (state.min_lod, state.max_lod),
        (key.lod_min, 4095 - key.lod_max_c)
    );
    assert_eq!(state.swizzle, swizzle);
}

pub(super) fn compare(bindings: &mut usize) -> usize {
    let lod = [
        f32::NEG_INFINITY,
        -1.0,
        -0.0,
        0.5 / 256.0,
        1.0,
        1.5,
        3.0,
        15.996,
        16.0,
        f32::INFINITY,
        f32::NAN,
    ];
    let mut count = 0;
    for lo in lod {
        for hi in lod {
            for a in 0..=u8::MAX {
                for i in 0..SLOTS as u8 {
                    let input = Sampler {
                        valid: u8::from(i != 0),
                        min_linear: i & 1,
                        mag_linear: (i >> 1) & 1,
                        addr_s: a % 8,
                        addr_t: i % 8,
                        addr_r: a,
                        normalized: (i >> 2) & 1,
                        border: a / 8 % 4,
                        mip: a / 32 % 4,
                        compare: i % 8,
                        max_aniso: a,
                        lod_clamp: i & 1,
                        lod_min: lo,
                        lod_max: hi,
                    };
                    let key = Key::bound(input);
                    assert!(key == bound(input));
                    binding(Some(key), [2, 3, 0, 1], 0x0502_0304);
                    *bindings += 1;
                    count += 1;
                }
            }
        }
    }
    for i in 0..=u64::from(u16::MAX) {
        let bits = i | ((i & 255) << 16) | (i << 24) | ((65535 - i) << 40) | ((i & 3) << 56);
        assert!(inline(bits) == decode(bits));
        count += 1;
    }
    count
}
