//! Compare sparse reads and base copies with the original texture_access.h
//! rules across the full TMU binding matrix.
use super::{Fetches, SLOTS, Texture, View, selected_handles};

impl Fetches {
    pub(crate) fn masks(self) -> [u32; 2] {
        [self.base, self.other]
    }
}

fn raster(src: &Texture, grid: [u32; 3], threads: bool) -> bool {
    if src.kind != 0 || src.layers > 1 || src.levels > 1 {
        return false;
    }
    let pixels = u64::from(src.width) * u64::from(src.height);
    if pixels < (1 << 20) {
        return false;
    }
    let [x, y, z] = grid.map(u64::from);
    let (x, y) = if threads { (x, y) } else { (x * 16, y * 16) };
    z == 1 && x != 0 && y != 0 && x <= pixels / 16 / y
}

fn base_copy(
    uses: Fetches,
    textures: &[Texture; SLOTS],
    buffers: &[u32; 31],
    active: u32,
    written: u32,
) -> bool {
    let src = &textures[15];
    if uses.base & !uses.other & (1 << 15) == 0
        || src.kind != 0
        || src.layers > 1
        || src.levels <= 1
        || src.levels > 15
        || src.handle == 0
    {
        return false;
    }
    for (i, texture) in textures.iter().enumerate() {
        if i != 15 && active & (1 << i) != 0 && texture.handle == src.handle {
            return false;
        }
    }
    for (i, &buffer) in buffers.iter().enumerate() {
        if written & (1 << i) != 0 && buffer == src.handle {
            return false;
        }
    }
    true
}

pub(crate) fn decisions() {
    let mut textures = [Texture::default(); SLOTS];
    let mut buffers = [0; 31];
    textures[0].handle = 7;
    buffers[30] = 7;
    let local = [16, 16, 1];
    let grids = [
        [0, 1, 1],
        [1, 0, 1],
        [16, 16, 1],
        [17, 16, 1],
        [256, 256, 1],
        [257, 256, 1],
        [1, 1, 2],
        [u32::MAX, u32::MAX, 1],
    ];
    for levels in 0..=16 {
        for flags in 0..256 {
            textures[15] = Texture {
                width: if flags & 1 != 0 { 1024 } else { 1023 },
                height: 1024,
                handle: if flags & 2 != 0 { 7 } else { 0 },
                kind: if flags & 4 != 0 { 3 } else { 0 },
                layers: if flags & 8 != 0 { 2 } else { 1 },
                levels,
                ..Texture::default()
            };
            let src = &textures[15];
            let uses = Fetches {
                base: if flags & 16 != 0 { 1 << 15 } else { 0 },
                other: if flags & 32 != 0 { 1 << 15 } else { 0 },
            };
            let active = (1 << 15) | u32::from(flags & 64 != 0);
            let written = if flags & 128 != 0 { 1 << 30 } else { 0 };
            let reads = selected_handles(active, |i| textures[i].handle);
            let writes = selected_handles(written, |i| buffers[i]);
            assert_eq!(
                uses.base_copy(15, src.into(), &reads, &writes),
                base_copy(uses, &textures, &buffers, active, written)
            );
            for grid in grids {
                assert_eq!(
                    View::from(src).raster(&grid, &local, None),
                    raster(src, grid, false)
                );
                assert_eq!(
                    View::from(src).raster(&grid, &local, Some(&grid)),
                    raster(src, grid, true)
                );
            }
        }
    }
}
