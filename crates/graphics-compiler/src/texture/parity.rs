//! Original format, sampler and variant comparisons from tests/graphics/texture.
//! Check the whole fragment key, including the eight trailing inline samplers.
use super::format::{
    self,
    parity::{self, CATALOG},
};
use super::{INLINE, Key, SLOTS, StageKey};

mod keys;
mod samplers;

#[derive(Clone, Copy, Default, PartialEq)]
struct Variant {
    raster_mask: u32,
    formats: [u8; SLOTS],
    swizzles: [u32; SLOTS],
    samplers: [Key; SLOTS + INLINE],
}

impl Variant {
    fn stage(&mut self) -> StageKey<'_> {
        StageKey {
            formats: &mut self.formats,
            swizzles: &mut self.swizzles,
            samplers: &mut self.samplers,
        }
    }

    fn canonicalize(&mut self, textures: u32, samplers: u32, used: &[u32; SLOTS]) {
        let mut memory_textures = 0;
        let mut memory_samplers = 0;
        for (slot, &mask) in used.iter().enumerate() {
            let index = self.formats[slot];
            if textures & (1 << slot) == 0 || index == 0 {
                continue;
            }
            let mut linear = false;
            for (s, key) in self.samplers[..SLOTS].iter().enumerate() {
                if mask & (1 << s) != 0 && (key.min_linear != 0 || key.mag_linear != 0) {
                    linear = true;
                }
            }
            let sampled = CATALOG[usize::from(index - 1)].sampled();
            if self.raster_mask & (1 << slot) != 0
                || sampled.is_none_or(|(_, _, wide)| wide && linear)
            {
                memory_textures |= 1 << slot;
                memory_samplers |= mask;
            }
        }
        let half = CATALOG.iter().position(|f| f.metal == 115).unwrap() as u8 + 1;
        for (t, index) in self.formats.iter_mut().enumerate() {
            if textures & (1 << t) == 0 || *index == 0 || memory_textures & (1 << t) != 0 {
                continue;
            }
            if let Some((_, _, wide)) = CATALOG[usize::from(*index - 1)].sampled() {
                self.swizzles[t] = 0;
                if !wide {
                    *index = half;
                }
            }
        }
        for (s, k) in self.samplers[..SLOTS].iter_mut().enumerate() {
            if samplers & (1 << s) == 0 || memory_samplers & (1 << s) != 0 {
                continue;
            }
            *k = Key {
                used: k.used,
                normalized: k.normalized,
                min_linear: k.min_linear,
                mag_linear: k.mag_linear,
                mip: k.mip,
                lod_min: k.lod_min,
                lod_max_c: k.lod_max_c,
                ..Key::default()
            };
        }
    }
}

fn variants() -> usize {
    let mut count = 0;
    for first in 0..CATALOG.len() {
        for mask in 0..=u8::MAX {
            let textures = if mask & 1 != 0 { 0xffff } else { 0x5555 };
            let samplers = if mask & 2 != 0 { 0xffff } else { 0xaaaa };
            let used = core::array::from_fn(|t| {
                let mut set = 1 << t;
                if mask & 8 != 0 {
                    set |= 1 << ((t + 1) % 16);
                }
                set
            });
            let mut expected = Variant {
                raster_mask: if mask & 4 != 0 { 0x4444 } else { 0 },
                formats: core::array::from_fn(|t| {
                    if mask & 16 != 0 && t & 1 != 0 {
                        0
                    } else {
                        1 + ((first + t) % CATALOG.len()) as u8
                    }
                }),
                swizzles: [0x0502_0304; SLOTS],
                samplers: core::array::from_fn(|j| Key {
                    used: 1,
                    min_linear: (mask >> 5) & 1,
                    mag_linear: (mask >> 6) & 1,
                    normalized: mask >> 7,
                    addr_s: 4,
                    addr_t: 2,
                    addr_r: 3,
                    mip: 2,
                    border: 2,
                    compare: 6,
                    aniso: 8,
                    lod_min: j as u16,
                    lod_max_c: 9,
                    ..Key::default()
                }),
            };
            let mut actual = expected;
            expected.canonicalize(textures, samplers, &used);
            super::canonicalize(
                &mut actual.formats,
                &mut actual.swizzles,
                (&mut actual.samplers[..SLOTS]).try_into().unwrap(),
                textures,
                samplers,
                &used,
                actual.raster_mask,
            );
            assert!(
                expected == actual,
                "fragment format {first}, mask {mask:02x}"
            );
            count += 1;
        }
    }
    count
}

#[test]
fn compiler_keys() {
    let mut formats = 0;
    let mut bindings = 0;
    for metal in (0..=1024).chain([u32::MAX]) {
        let Some(entry) = parity::compare(metal) else {
            continue;
        };
        formats += 1;
        let Some((_, channels, _)) = entry.sampled() else {
            continue;
        };
        // Every four-channel swizzle, including constants and illegal selectors.
        for bits in 0..4096 {
            let mut app = 0;
            for c in 0..4 {
                app |= ((bits >> (3 * c)) & 7) << (8 * c);
            }
            let expected = samplers::normalize(app);
            assert_eq!(super::normalize(app), expected);
            if expected != u32::MAX {
                samplers::binding(None, channels, expected);
                bindings += 1;
            }
        }
    }
    assert_eq!(formats, CATALOG.len());
    for key in [0, formats as u8 + 1, u8::MAX] {
        assert!(format::from_key(key).is_none());
    }
    keys::compare();
    keys::compute();
    let samplers = samplers::compare(&mut bindings);
    let variants = variants();
    println!(
        "PASS {formats} formats, {samplers} sampler keys, {bindings} hardware bindings, {variants} fragment variants"
    );
}
