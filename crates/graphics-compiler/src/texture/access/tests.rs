//! Compute copies and dispatch sizes from tests/graphics/test_texture_access.c.
use super::*;

#[test]
fn compute_copies() {
    let mut textures = [Texture::default(); SLOTS];
    let mut buffers = [0; 31];
    textures[3] = Texture {
        handle: 7,
        levels: 3,
        offset: 8192,
        ..Texture::default()
    };
    let mut uses = Fetches { base: 0, other: 0 };
    let bit = 1 << 3;
    let base_copy =
        |uses: Fetches, textures: &[Texture; SLOTS], buffers: &[u32; 31], active, written| {
            let handles = selected_handles(active, |i| textures[i].handle);
            let writes = selected_handles(written, |i| buffers[i]);
            uses.base_copy(3, (&textures[3]).into(), &handles, &writes)
        };
    assert!(!base_copy(uses, &textures, &buffers, bit, 0));
    uses = uses.record(3, true).record(3, true);
    assert!(base_copy(uses, &textures, &buffers, bit, 0));
    textures[1].handle = 7;
    buffers[30] = 7;
    assert!(!base_copy(uses, &textures, &buffers, bit | 2, 0));
    assert!(!base_copy(uses, &textures, &buffers, bit, 1 << 30));
    assert!(base_copy(uses, &textures, &buffers, bit, 0));
    assert_eq!((textures[3].offset, textures[3].levels), (8192, 3));
    textures[3].kind = TEX_3D;
    assert!(!base_copy(uses, &textures, &buffers, bit, 0));
    textures[3].kind = 0;
    uses = uses.record(3, false);
    assert!(!base_copy(uses, &textures, &buffers, bit, 0));
    uses = Fetches { base: 0, other: 0 }
        .record(3, false)
        .record(3, true);
    assert!(!base_copy(uses, &textures, &buffers, bit, 0));
}

#[test]
fn raster_reads() {
    let mut src = Texture {
        width: 1920,
        height: 1080,
        ..Texture::default()
    };
    let local = [32, 32, 1];
    let mut groups = [10, 10, 1];
    let mut grid = [320, 320, 1];
    assert!(View::from(&src).raster(&groups, &local, Some(&grid)));
    assert!(View::from(&src).raster(&groups, &local, None));
    groups = [60, 34, 1];
    assert!(!View::from(&src).raster(&groups, &local, None));
    grid[0] = 405;
    assert!(View::from(&src).raster(&groups, &local, Some(&grid)));
    grid[0] += 1;
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
    grid = [128, 128, 2];
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
    grid[2] = 1;
    assert!(View::from(&src).raster(&groups, &local, Some(&grid)));
    src.kind = TEX_2D_MS;
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
    src.kind = 0;
    src.layers = 2;
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
    src.layers = 1;
    src.levels = 2;
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
    src.levels = 1;
    groups = [u32::MAX, u32::MAX, 1];
    assert!(!View::from(&src).raster(&groups, &local, None));
    src.width = 512;
    src.height = 512;
    assert!(!View::from(&src).raster(&groups, &local, Some(&grid)));
}
