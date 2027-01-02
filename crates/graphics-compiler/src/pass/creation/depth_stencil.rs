//! Independent sample addresses and render-pass expectations from
//! tests/graphics/test_depth_stencil.c at 589975d5.

use super::{Attachment, Descriptor, Formats};
use crate::pass::{Texture, V3d};
use crate::pass_ffi::depth_stencil::{Fixture, Transfer, bind_depth, move_rows};
use pectin_graphics_layout::image::{format::S8, uif_size};

// UIF S8 has 8 by 8 samples per microtile, four microtiles per block
// and four blocks per column. Odd XOR columns swap page-cache halves.
fn s8_at(x: u32, y: u32, block_rows: u32) -> usize {
    let column = x / 64;
    let mut row = y / 16;
    if block_rows.is_multiple_of(32) && !column.is_multiple_of(2) {
        row ^= 16;
    }
    ((column * block_rows + row) * 1024
        + x / 16 % 4 * 256
        + (y / 8 % 2 * 2 + x / 8 % 2) * 64
        + y % 8 * 8
        + x % 8) as usize
}

pub(crate) fn rows() {
    for (size, blocks, region) in [
        ([131, 156], 10, [0, 0, 131, 156]),
        ([131, 156], 10, [3, 5, 90, 77]),
        ([131, 156], 10, [130, 155, 1, 1]),
        ([200, 512], 32, [0, 0, 200, 512]),
        ([200, 512], 32, [61, 250, 71, 23]),
        ([1, 1], 1, [0, 0, 1, 1]),
    ] {
        let [width, height] = size;
        let [x0, y0, w, h] = region;
        let bytes = V3d.stencil_pitch(width, height, false) * height;
        let pitch = w + 5;
        let mut image = vec![0xa5; bytes as usize];
        let mut want = image.clone();
        let mut input = vec![0x11; (pitch * h) as usize];
        let mut output = input.clone();
        for y in 0..h {
            for x in 0..w {
                let sample = (x * 7 + y * 13 + 1) as u8;
                input[(y * pitch + x) as usize] = sample;
                want[s8_at(x0 + x, y0 + y, blocks)] = sample;
            }
        }
        move_rows(&mut image, size, region, &mut input, pitch, false);
        assert!(image == want);
        move_rows(&mut image, size, region, &mut output, pitch, true);
        assert!(output == input && image == want);
    }
}

fn combined_pitch(width: u32, height: u32) -> u32 {
    V3d.stencil_pitch(width, height, true)
}

// With no draws, the generic tile list starts at the beginning of the
// indirect buffer. Verify the encoded addresses and every transfer field.
fn transfers(
    fixture: &mut Fixture<'_>,
    mut pd: Descriptor,
    load: u8,
    store: u8,
    stencil_rows: u32,
) {
    pd.depth.load = if load & 1 != 0 { 1 } else { 2 };
    pd.stencil.load = if load & 2 != 0 { 1 } else { 2 };
    let mut pass = fixture.begin(&pd);
    let [depth, stencil] = pass.state().aspects;
    assert_eq!(depth.fields().0.bo, stencil.fields().0.bo);
    pass.stores(store);
    let mut packets = pass.finish(true);
    assert_eq!(packets.opcode(), 125);
    packets.skip(1);
    let pitch = pd.depth.pitch / 2;
    let rows = pd.depth.height * if pd.samples == 4 { 2 } else { 1 };
    let layout = if stencil_rows.is_multiple_of(32) {
        5
    } else {
        4
    };
    let base = pd.depth.va + pd.depth.offset;
    for (storing, mask) in [(false, load), (true, store)] {
        if storing {
            assert_eq!(packets.opcode(), 26);
            packets.skip(1);
        }
        for i in 0..2 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let want = Transfer {
                buffer: if i == 0 { 9 } else { 10 },
                format: if i == 0 { 40 } else { 44 },
                address: base + i * pitch * rows,
                memory: if i == 0 { 0 } else { layout },
                stride: if i == 0 { pitch } else { stencil_rows },
                decimate: if pd.samples == 4 { 3 } else { 0 },
            };
            assert_eq!(packets.transfer(storing), want);
        }
    }
    assert_eq!(packets.opcode(), if load == 3 { 27 } else { 25 });
}

fn views() {
    let mut image = Texture {
        pixel_format: 260,
        owned_bo: 1,
        offset: 4096,
        width: 65,
        height: 47,
        pitch: combined_pitch(65, 47),
        levels: 2,
        ..Texture::default()
    };
    image.level_pitch[..2].copy_from_slice(&[combined_pitch(65, 47), combined_pitch(32, 23)]);
    image.level_offset[..2].copy_from_slice(&[4096, 4096 + 47 * combined_pitch(65, 47)]);
    let mut view = image;
    bind_depth(&mut view);
    assert_eq!(view.pixel_format, 252);
    assert_eq!(view.offset, image.offset);
    assert_eq!(view.pitch * 2, image.pitch);
    assert_eq!(view.level_pitch[0], view.pitch);
    assert_eq!(view.level_pitch[1] * 2, image.level_pitch[1]);
    assert_eq!(view.level_offset[1], image.level_offset[1]);
    assert_eq!(
        view.source_span(),
        47 * image.pitch + 23 * view.level_pitch[1]
    );
    let mut view = Texture {
        owned_bo: 0,
        ..image
    };
    bind_depth(&mut view);
    assert_eq!((view.pixel_format, view.pitch), (260, image.pitch));
    let mut view = Texture {
        kind: 3,
        layers: 2,
        ..image
    };
    bind_depth(&mut view);
    assert_eq!((view.pixel_format, view.pitch), (260, image.pitch));
}

pub(crate) fn passes(fixture: &mut Fixture<'_>, (handle, va): (u32, u32)) {
    let mut pd = Descriptor {
        width: 65,
        height: 47,
        ..Descriptor::default()
    };
    for f in 1..=2 {
        pd.samples = f * f;
        pd.depth = Attachment {
            pixel_format: 260,
            handle,
            va,
            width: pd.width,
            height: pd.height,
            offset: 4096,
            pitch: combined_pitch(pd.width * f, pd.height * f),
            store: 1,
            clear: [0.75, 43., 0., 0.],
            ..Attachment::default()
        };
        pd.stencil = pd.depth;
        for load in 0..4 {
            for store in 1..4 {
                transfers(fixture, pd, load, store, 3 * f);
            }
        }
        pd.depth.pitch -= 64;
        fixture.reject(&pd);
        pd.depth = pd.stencil;
        pd.depth.load = 1;
        pd.stencil.store = 0;
        let mut pass = fixture.begin(&pd);
        assert!(pass.state().aspects[1].fields().0.bo.is_null());
        pass.split();
        let state = pass.state();
        let (_, _, load, store) = state.aspects[0].fields();
        assert!(load && store);
        let (stencil, _, load, store) = state.aspects[1].fields();
        assert!(load && !store);
        assert_eq!(stencil.bo, state.scratch);
        assert!(!state.scratch.is_null());
        pass.finish(false);
    }
    pd.width = 1;
    pd.height = 1;
    pd.samples = 1;
    for attachment in [&mut pd.depth, &mut pd.stencil] {
        attachment.width = 1;
        attachment.height = 1;
        attachment.pitch = combined_pitch(1, 1);
    }
    assert_eq!(pd.depth.pitch, 2048);
    transfers(fixture, pd, 3, 3, 1);
    pd.stencil.pitch = 128;
    pd.stencil.load = 1;
    fixture.reject(&pd);

    // The first narrow tile needs four bank-padding rows. Exactly 32
    // block rows use XOR addressing instead.
    pd.width = 835;
    for (height, rows) in [(540, 38), (512, 32)] {
        pd.height = height;
        for attachment in [&mut pd.depth, &mut pd.stencil] {
            attachment.width = pd.width;
            attachment.height = height;
            attachment.pitch = combined_pitch(pd.width, height);
        }
        transfers(fixture, pd, 3, 3, rows);
    }

    pd.width = 65;
    pd.height = 47;
    views();

    // Two layers with independent pitches and slice strides.
    pd.samples = 1;
    pd.layers = 2;
    pd.depth = Attachment {
        pixel_format: 252,
        handle,
        va,
        width: pd.width,
        height: pd.height,
        pitch: 320,
        layer_stride: 16384,
        load: 1,
        store: 1,
        ..Attachment::default()
    };
    pd.stencil = Attachment {
        pixel_format: 253,
        handle,
        va,
        width: pd.width,
        height: pd.height,
        offset: 32768,
        pitch: V3d.stencil_pitch(65, 47, false),
        layer_stride: 12288,
        load: 1,
        store: 1,
        ..Attachment::default()
    };
    assert_eq!(pd.stencil.pitch, 192);
    let pass = fixture.begin(&pd);
    let [depth, stencil] = pass.state().aspects;
    assert_eq!(depth.fields().1, 16384);
    let (surface, stride, _, _) = stencil.fields();
    assert_eq!(stride, 12288);
    assert_eq!((surface.offset, surface.stride), (32768, 128));
    assert_eq!((surface.tiling, surface.padded_height_ub), (1, 3));
    pass.finish(true);
    pd.stencil.layer_stride = 8192;
    fixture.reject(&pd);
    pd.stencil.layer_stride = 12288 + 16;
    fixture.reject(&pd);

    for f in 1..=2 {
        pd.layers = 1;
        pd.samples = f * f;
        pd.stencil = Attachment::default();
        pd.depth = Attachment {
            pixel_format: 250,
            handle,
            va,
            width: pd.width,
            height: pd.height,
            offset: 4096,
            pitch: 192 * f,
            load: 1,
            store: 1,
            ..Attachment::default()
        };
        let pass = fixture.begin(&pd);
        assert_eq!(pass.state().format, 7);
        let mut packets = pass.finish(true);
        packets.skip(1);
        let load = packets.transfer(false);
        assert_eq!((load.buffer, load.format), (9, 42));
        assert_eq!((load.memory, load.stride), (0, 192 * f));
        packets.skip(1);
        let store = packets.transfer(true);
        assert_eq!((store.buffer, store.format), (9, 42));
        assert_eq!((store.address, store.stride), (va + 4096, 192 * f));
        pd.depth.pitch = 128 * f;
        fixture.reject(&pd);
    }

    // Standalone Stencil8 with narrow last tiles.
    pd.samples = 1;
    pd.layers = 1;
    pd.width = 131;
    pd.height = 156;
    pd.depth = Attachment::default();
    pd.stencil = Attachment {
        pixel_format: 253,
        handle,
        va,
        width: 131,
        height: 156,
        offset: 65536,
        pitch: V3d.stencil_pitch(131, 156, false),
        load: 1,
        store: 1,
        ..Attachment::default()
    };
    assert_eq!(pd.stencil.pitch, 256);
    assert!(pd.stencil.pitch * 156 >= uif_size(131, 156, S8));
    let pass = fixture.begin(&pd);
    let [depth, stencil] = pass.state().aspects;
    assert!(depth.fields().0.bo.is_null() && !stencil.fields().0.bo.is_null());
    let mut packets = pass.finish(true);
    assert_eq!(packets.opcode(), 125);
    packets.skip(1);
    let load = packets.transfer(false);
    assert_eq!((load.buffer, load.format), (10, 44));
    assert_eq!((load.memory, load.stride), (4, 10));
    assert_eq!(load.address, va + 65536);
    assert_eq!(packets.opcode(), 26);
    packets.skip(1);
    let store = packets.transfer(true);
    assert_eq!((store.buffer, store.format), (10, 44));
    assert_eq!((store.memory, store.stride), (4, 10));
    assert_eq!(store.address, va + 65536);
    pd.stencil.pitch = 192;
    fixture.reject(&pd);
    pd.stencil.pitch = 256;
    pd.stencil.offset = 65536 + 16;
    fixture.reject(&pd);
}
