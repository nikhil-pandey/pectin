//! In-job searches from mfcs.c at 70faa14 and cached mip views at b9d1b4a.
use crate::pass::Texture;
use crate::shadow::{Acquisition, JobView, Key, LEVELS, Layout, MipStore, dirty_for_view};
use crate::shadow_ffi::fixture_views;

pub(super) fn jobs() {
    let mut cases = 0;
    let copies: [JobView; 32] = core::array::from_fn(|i| JobView {
        handle: 1 + i as u32 % 8,
        offset: 64,
        pitch: 512,
        width: 128,
        height: 64,
        format: 2,
        levels: 1,
    });
    for count in 0..=32 {
        let original = &copies[..count];
        fixture_views(original, |copies| {
            for flags in 0..256 {
                let mut missing = 0;
                let units: [JobView; 24] = core::array::from_fn(|index| JobView {
                    handle: 1 + index as u32 % 10,
                    offset: 64 + (flags & 1),
                    pitch: 512 + (flags & 2),
                    width: 128 + (flags & 4),
                    height: 64 + (flags & 8),
                    format: 2 + (flags & 16),
                    levels: flags >> 5,
                });
                for view in units {
                    let mut hit = u32::MAX;
                    let mut have = false;
                    for (i, copy) in original.iter().enumerate() {
                        if copy.handle == view.handle
                            && copy.offset == view.offset
                            && copy.pitch == view.pitch
                            && copy.width == view.width
                            && copy.height == view.height
                            && copy.levels == if view.levels > 1 { view.levels } else { 1 }
                        {
                            have = true;
                            if copy.format == view.format {
                                hit = i as u32;
                                break;
                            }
                        }
                    }
                    missing += u32::from(!have);
                    assert_eq!(view.lookup(copies), hit);
                    cases += 1;
                }
                fixture_views(&units, |units| {
                    assert_eq!(JobView::budget(copies, units), missing)
                });
            }
        });
    }
    println!(
        "PASS {cases} in-job texture lookups and {} capacity estimates",
        cases / 24
    );
}

struct Entry {
    key: Key,
    dirty: u32,
    valid: bool,
}

impl Entry {
    fn matches(&self, root: &Texture, format: u32) -> bool {
        let cached = &self.key;
        if cached.handle != root.handle
            || cached.level_offset[0] != root.offset
            || cached.width != root.width
            || cached.height != root.height
            || cached.level_pitch[0] != root.pitch
            || cached.format != format
            || (root.levels != 1 && cached.levels != root.levels)
            || cached.generation != root.generation
        {
            return false;
        }
        for level in 1..root.levels as usize {
            if cached.level_offset[level] != root.level_offset[level]
                || cached.level_pitch[level] != root.level_pitch[level]
            {
                return false;
            }
        }
        true
    }

    fn store(&mut self, root: &Texture, format: u32, store: &MipStore) {
        // The render target retains handle 42 even when the supplied root changes.
        if self.key.handle != 42 {
            return;
        }
        let mut changed = 0;
        if root.generation != 0
            && store.next_generation != 0
            && root.generation != store.next_generation
            && self.valid
            && root.kind == 0
            && root.layers <= 1
            && root.levels > 1
            && root.levels <= LEVELS as u32
            && store.raster != 0
            && self.matches(root, format)
        {
            for level in 0..self.key.levels as usize {
                if self.key.level_offset[level] == store.offset
                    && self.key.level_pitch[level] == store.stride
                    && store.level_width[level] == store.width
                    && store.level_height[level] == store.height
                {
                    changed |= 1 << level;
                }
            }
        }
        if changed == 0 {
            self.valid = false;
        } else {
            self.dirty |= changed;
            self.key.generation = store.next_generation;
        }
    }
}

fn view(root: &Texture, format: u32) -> Key {
    Key {
        generation: root.generation,
        handle: root.handle,
        width: root.width,
        height: root.height,
        format,
        levels: root.levels,
        level_offset: root.level_offset,
        level_pitch: root.level_pitch,
    }
}

pub(super) fn compare(levels: usize, level: usize, variant: u8) -> usize {
    let mut root = Texture {
        handle: 42,
        generation: 9,
        width: 16384,
        height: 16384,
        levels: levels as u32,
        ..Texture::default()
    };
    let mut format = 1; // MF_FORMAT_RGBA8_UNORM
    let mut store = MipStore {
        next_generation: root.generation + 1,
        offset: 0,
        stride: 0,
        width: 0,
        height: 0,
        layers: 0,
        is_2d: 1,
        raster: 1,
        level_width: [0; LEVELS],
        level_height: [0; LEVELS],
    };
    for i in 0..levels {
        store.level_width[i] = root.width >> i;
        store.level_height[i] = root.height >> i;
        root.level_offset[i] = 4096 + i as u32 * 8192;
        root.level_pitch[i] = 65536 >> i;
    }
    let cached = view(&root, format);
    let mut entry = Entry {
        key: cached,
        dirty: 0,
        valid: true,
    };
    store.width = store.level_width[level];
    store.height = store.level_height[level];
    store.offset = root.level_offset[level];
    store.stride = root.level_pitch[level];
    match variant {
        0 => {}
        1 => root.levels = 1,
        2 => root.levels = LEVELS as u32 + 1,
        3 => root.handle += 1,
        4 => root.width += 1,
        5 => root.height += 1,
        6 => root.level_offset[level] += 1,
        7 => root.level_pitch[level] += 1,
        8 => root.generation = 0,
        9 => root.generation += 1,
        10 => store.next_generation = 0,
        11 => store.next_generation = root.generation,
        12 => root.layers = 1,
        13 => root.layers = 2,
        14 => root.kind = 3, // MFCS_TEX_2D_ARRAY
        15 => format = 0,    // MF_FORMAT_BGRA8_UNORM
        16 => store.raster = 0,
        17 => store.offset += 1,
        18 => store.stride += 1,
        19 => store.width += 1,
        20 => store.height += 1,
        _ => unreachable!(),
    }
    root.offset = root.level_offset[0];
    root.pitch = root.level_pitch[0];
    let view = view(&root, format);
    let key = Key::new(&root, format);
    assert_eq!(key.generation, view.generation);
    assert_eq!(key.handle, view.handle);
    assert_eq!((key.width, key.height), (view.width, view.height));
    assert_eq!((key.format, key.levels), (view.format, view.levels));
    for i in 0..LEVELS {
        let used = i == 0 || (root.levels <= LEVELS as u32 && i < root.levels as usize);
        assert_eq!(
            key.level_offset[i],
            if used { view.level_offset[i] } else { 0 }
        );
        assert_eq!(
            key.level_pitch[i],
            if used { view.level_pitch[i] } else { 0 }
        );
    }

    let mut cases = 0;
    for mask in [0, 1, 1 << level, (1 << levels) - 1] {
        entry.dirty = mask;
        let dirty = if root.levels == 1 { mask & 1 } else { mask };
        assert_eq!(dirty_for_view(mask, root.levels), dirty);
        for pins in 0..=1 {
            let hit =
                root.generation != 0 && entry.matches(&root, format) && !(dirty != 0 && pins != 0);
            assert_eq!(cached.lookup(&view, mask, pins), hit.then_some(dirty));
            for render in [false, true] {
                let refresh = if hit { dirty } else { u32::MAX };
                let plan = Acquisition::plan(root.levels, refresh, render);
                let layout = if hit {
                    Layout::Cached
                } else if root.levels > LEVELS as u32 {
                    Layout::Invalid
                } else if root.levels > 1 {
                    Layout::Chain
                } else {
                    Layout::Single
                };
                assert!(plan.layout == layout);
                assert_eq!(plan.copy_now, if render { 0 } else { refresh });
                assert_eq!(plan.deferred, render && (!hit || dirty != 0));
                assert_eq!(plan.hit, hit && (!render || dirty == 0));
            }
            cases += 1;
        }
    }
    entry.dirty = 0;
    store.layers = root.layers;
    store.is_2d = u32::from(root.kind == 0);
    entry.store(&root, format, &store);
    let changed = cached.changed_levels(&view, &store);
    assert_eq!(changed, entry.dirty);
    assert_eq!(!entry.valid, changed == 0);
    if changed != 0 {
        assert_eq!(entry.key.generation, store.next_generation);
    }
    cases
}
