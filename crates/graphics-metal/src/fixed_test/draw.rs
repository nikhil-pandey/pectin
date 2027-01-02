//! Fixed-function Metal cases from tests/graphics/test_draw.c and grid_cases.h.
use super::*;
use crate::fixed_draw::Uniform;
use crate::fixed_texture::mip_count;
use pectin_graphics_layout::Grid;

#[repr(C, align(32))]
struct Storage {
    data: [u32; 256],
    commands: [u8; 256],
}

static CONSTANTS: [u32; 44] = {
    let mut values = [0; 44];
    values[0] = 0x1234;
    values[1] = 0x5678;
    values
};

impl Storage {
    fn new() -> Self {
        Self {
            data: [0; 256],
            commands: [0; 256],
        }
    }

    fn context(&mut self) -> Renderer {
        self.data.fill(0xcccccccc);
        self.commands.fill(0xcc);
        let commands = self.commands.as_mut_ptr();
        Renderer {
            programs: Buffer {
                address: 0x10000,
                ..Buffer::default()
            },
            indirect: Buffer {
                handle: 1,
                address: 0x500000,
                size: 1024,
                cpu: self.data.as_mut_ptr().cast(),
            },
            pass: Pass {
                active: true,
                binning: Commands {
                    base: commands,
                    cursor: commands,
                    address: 0x200000,
                    capacity: 256,
                },
                ..Pass::default()
            },
            ..Renderer::default()
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: Every byte of the aligned word array is initialized.
        unsafe { core::slice::from_raw_parts(self.data.as_ptr().cast(), 1024) }
    }
}

fn draw(width: u32) {
    let mut storage = Storage::new();
    let mut ctx = storage.context();
    let mut draw = Draw {
        pipe: 8,
        layout: &pectin_mesh,
        vertex: 0x220000,
        first: 5,
        count: 9,
        limit: 14,
        index_width: width,
        index: 0x300000,
        index_bytes: 512,
        blend: 1,
        bindings: Inputs {
            constants: CONSTANTS.as_ptr(),
            storage: [0x330000, 0x440000, 0],
        },
        ..Draw::default()
    };
    // SAFETY: Both command mappings belong to storage and remain stationary.
    // Shader constants and the mesh layout are immutable for every call.
    let encode = |ctx: &mut Renderer, draw| unsafe { commands::draw(ctx, draw) != 0 };
    assert!(encode(&mut ctx, draw));
    assert_eq!((ctx.pass.draws, ctx.pass.indirect_bytes), (1, 544));
    let state = [
        0x60, 7, 0x70, 0x88, 0x53, 1, 0x54, 0x10, 7, 0x71, 1, 0x40, 0xc4, 1, 0x50, 0,
    ];
    assert_eq!(storage.commands[..state.len()], state);
    let tail: &[u8] = if width != 0 {
        &[
            0x2c,
            0,
            0,
            0x30,
            0,
            0,
            2,
            0,
            0,
            0x20,
            if width == 4 { 0x84 } else { 0x44 },
            9,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]
    } else {
        &[0x24, 4, 9, 0, 0, 0, 5, 0, 0, 0]
    };
    let end = state.len() + tail.len();
    assert_eq!(&storage.commands[state.len()..end], tail);
    assert_eq!(
        ctx.pass.binning.cursor.cast_const(),
        storage.commands.as_ptr().wrapping_add(end)
    );
    for (i, offset) in [0, 12, 24, 40].into_iter().enumerate() {
        let attribute = &storage.data[120 + 4 * i..];
        assert_eq!(attribute[0], draw.vertex + offset);
        assert_eq!((attribute[2], attribute[3]), (48, draw.limit));
    }
    assert!(!encode(&mut ctx, draw));
    assert_eq!((ctx.pass.draws, ctx.pass.indirect_bytes), (1, 544));

    let mut ctx = storage.context();
    ctx.indirect.size = 543;
    assert!(!encode(&mut ctx, draw));
    assert_eq!((ctx.pass.indirect_bytes, ctx.pass.draws), (448, 0));
    assert_eq!(
        ctx.pass.binning.cursor.cast_const(),
        storage.commands.as_ptr()
    );
    draw.index_width = 2;
    draw.index = 0;
    let mut ctx = storage.context();
    assert!(!encode(&mut ctx, draw));
    assert_eq!(ctx.pass.indirect_bytes, 0);
}

#[repr(C)]
struct ProgramPrefix {
    _offset: u16,
    uniforms: Range,
}
layout!(ProgramPrefix, 6, 2, uniforms = 2);

// SAFETY: fixed.c checks the generated program prefix. The table,
// its count and the selected program remain fixed for this executable.
unsafe extern "C" {
    static pectin_test_saxpy: *const ProgramPrefix;
    static pectin_test_bindings: *const Uniform;
    static pectin_test_entries: usize;
}

fn compute() {
    let mut storage = Storage::new();
    let mut ctx = storage.context();
    let inputs = Inputs {
        constants: CONSTANTS.as_ptr(),
        storage: [10, 11, 12],
    };
    ctx.pass.indirect_bytes = 1;
    let mut stream = Stream {
        size: ctx.indirect.size,
        base: ctx.indirect.address,
        used: ctx.pass.indirect_bytes,
    };
    // SAFETY: The generated SAXPY range indexes the published uniform
    // table. The constants and mapped stream remain live through the write.
    let gpu = unsafe {
        Bindings {
            table: pectin_test_bindings,
            entries: pectin_test_entries,
            width: ctx.pass.target.width,
            height: ctx.pass.target.height,
            cpu: ctx.indirect.cpu,
            constants: inputs.constants,
            storage: inputs.storage,
        }
        .write(&mut stream, (*pectin_test_saxpy).uniforms)
    };
    assert_eq!(gpu, 0x500004);
    assert_eq!(
        storage.data[1..11],
        [0xffff, 0, 26, 0x1234, 0x5678, 12, 11, 12, 10, 0]
    );
    assert_eq!((stream.used, storage.data[11]), (48, 0xcccccccc));
}

fn textures() {
    assert_eq!(mip_count(1920, 1080), 0);
    assert_eq!(mip_count(256, 16), 0);
    assert_eq!(mip_count(4096, 2048), 6);
    let texture = Texture::new(512, 256, mip_count(512, 256));
    let surface = texture.surface();
    assert_eq!(
        (texture.last_level, texture.xor_rows, texture.rows),
        (4, true, 32)
    );
    assert_eq!((surface.base, surface.bytes), (176128, 704512));
    let request = texture.transfer(0x400000, 0x456000, 512);
    assert_eq!((request.ioc, request.ios), (0x207040, 0x01000200));
    assert_eq!((request.icfg, request.iis), (0x40000, 512));
    assert_eq!((request.ioa, request.iia), (0x456000, 0x400000));

    let texture = Texture::new(8, 514, 3);
    let surface = texture.surface();
    assert!(!texture.xor_rows);
    assert_eq!(texture.rows, 65);
    assert_eq!((surface.base, surface.bytes), (8192, 78848));
    let mut storage = Storage::new();
    let mut ctx = storage.context();
    let (mut image, mut filter) = (0, 0);
    ctx.pass.indirect_bytes = 3;
    // SAFETY: The aligned data mapping covers both advertised sizes.
    // The addresses are separate outputs, disjoint from the command stream.
    let sample = |ctx: &mut Renderer, image: &mut u32, filter: &mut u32| unsafe {
        texture::sampler(ctx, texture, 0x456000, true, true, false, (image, filter))
    };
    ctx.indirect.size = 95;
    assert!(!sample(&mut ctx, &mut image, &mut filter));
    assert_eq!((ctx.pass.indirect_bytes, image, filter), (32, 0, 0));
    ctx.indirect.size = 96;
    assert!(sample(&mut ctx, &mut image, &mut filter));
    assert_eq!(
        (ctx.pass.indirect_bytes, image, filter),
        (96, 0x500020, 0x500040)
    );
    assert_eq!(
        storage.bytes()[32..49],
        [
            0, 0x60, 0x45, 0, 1, 0, 0, 0x20, 0, 2, 0x42, 0, 0x40, 0xa8, 0xb1, 3, 0x40
        ]
    );
    assert_eq!(storage.bytes()[64..72], [8, 0, 0, 0x30, 0, 0, 0x40, 0x60]);
}

fn pass() {
    for x in 1..=256 {
        for y in 1..=256 {
            for limit in [255, 256] {
                let grid = Grid::new(x, y, limit);
                assert!(grid.columns <= 255 && grid.rows <= 255);
                assert!(grid.columns * grid.rows <= limit);
                assert!(grid.width * grid.columns >= x && grid.height * grid.rows >= y);
                assert!((grid.columns - 1) * grid.width < x && (grid.rows - 1) * grid.height < y);
                assert!(grid.height == grid.width || grid.height == grid.width + 1);
            }
        }
    }
    assert_eq!(Grid::new(16, 16, 256).rows, 16);
    assert_eq!(Grid::new(16, 16, 255).rows, 8);
    let mut storage = Storage::new();
    let mut render = [0u8; 1536];
    let mut ctx = storage.context();
    ctx.initialized = true;
    ctx.binning = Buffer {
        handle: 1,
        address: 0x100000,
        size: 256,
        cpu: ctx.pass.binning.base,
    };
    ctx.rendering = Buffer {
        handle: 2,
        address: 0x200000,
        size: 1536,
        cpu: render.as_mut_ptr(),
    };
    ctx.indirect.handle = 3;
    ctx.vertices.handle = 4;
    ctx.tiles.address = 0xa00000;
    ctx.tile_state.address = 0xc00000;
    let target = Target {
        address: 0x700000,
        width: 1024,
        height: 1024,
        pitch: 4096,
        ..Target::default()
    };
    // SAFETY: The render and binning regions stay stationary and separate.
    // Their original capacities cover both passes and both clip packets.
    let clip = unsafe {
        assert!(pass::begin(&mut ctx, target));
        let offset = ctx.pass.binning.cursor.addr() - ctx.pass.binning.base.addr();
        pass::clip(&mut ctx, 1021, 1022, u32::MAX, u32::MAX);
        offset
    };
    assert_eq!(
        storage.commands[clip + 1..clip + 9],
        [0xfd, 3, 0xfe, 3, 3, 0, 2, 0]
    );
    // SAFETY: Only the active pass owns the live command mappings.
    let clear = unsafe { pass::batch(&mut ctx) };
    assert_eq!(
        (clear.cl.bcl_start, clear.cl.bcl_end, clear.post_sync_count),
        (0, 0, 0)
    );
    assert_eq!((clear.cl.rcl_start, clear.cl.rcl_end), (0x200100, 0x20045d));
    assert_eq!((clear.pre_sync_count, clear.pre_sync_handles[2]), (3, 3));
    assert_eq!(
        render[..18],
        [
            0x7d, 0x1a, 0x1d, 0, 0xb0, 1, 0, 0, 1, 0, 4, 0, 0, 0x70, 0, 0x19, 0x1b, 0x12
        ]
    );
    let next = Target {
        handle: 7,
        width: 2172,
        height: 3024,
        pitch: 8688,
        clear: 15397,
        load: true,
        ..target
    };
    // SAFETY: No GPU uses the prior lists. The second pass reuses their mappings.
    unsafe {
        assert!(pass::begin(&mut ctx, next));
        pass::clip(&mut ctx, 1, 1, 1, 1);
    }
    ctx.pass.draws = 1;
    ctx.pass.vertex_bytes = 1;
    for handle in 100..138 {
        ctx.pass.reference(handle);
    }
    // SAFETY: Both lists still belong to this active pass.
    let draw = unsafe { pass::batch(&mut ctx) };
    assert_eq!((draw.cl.bcl_start, draw.cl.bcl_end), (0x100000, 0x100053));
    assert_eq!((draw.cl.rcl_start, draw.cl.rcl_end), (0x200100, 0x20039d));
    assert_eq!((draw.pre_sync_count, draw.pre_sync_handles[31]), (32, 126));
    assert_eq!((draw.pre_sync_handles[3], draw.pre_sync_handles[4]), (4, 7));
    assert_eq!((draw.post_sync_count, draw.post_sync_handles[0]), (1, 7));
}

fn mesh_input() {
    // SAFETY: The mesh reader accepts null even with a full uniform size.
    let defaults = unsafe { geometry::mesh_input(null(), 176) };
    assert!(!defaults.has_uv);
    // SAFETY: The null source selects fully initialized defaults.
    let words = defaults.constants.map(|word| unsafe { word.assume_init() });
    for i in 0..16 {
        assert_eq!(words[16 + i], f32::from(i % 5 == 0).to_bits());
        assert_eq!(words[i], words[16 + i]);
    }
    assert_eq!((words[33], words[35]), (1f32.to_bits(), 0.25f32.to_bits()));
    assert_eq!((words[38], words[39]), (5f32.to_bits(), 0.45f32.to_bits()));
    #[repr(align(16))]
    struct Source([u8; 192]);
    let bytes = Source(core::array::from_fn(|i| (i + 1) as u8));
    for offset in 0..16 {
        for size in 0..=192 - offset {
            let src = &bytes.0[offset..offset + size];
            // SAFETY: The immutable span may begin at any byte offset.
            let input = unsafe { geometry::mesh_input(src.as_ptr(), size) };
            assert_eq!(input.has_uv, size >= 176);
            let mut expected = words;
            if size >= 80 {
                let count = if size >= 176 { 44 } else { 20 };
                for (i, word) in src.as_chunks::<4>().0.iter().take(count).enumerate() {
                    let index = if count == 20 && i >= 16 { i + 16 } else { i };
                    expected[index] = u32::from_ne_bytes(*word);
                }
            }
            // SAFETY: Every byte of this fixture, including offsets
            // before and after the compact and full forms, is initialized.
            let actual = input.constants.map(|word| unsafe { word.assume_init() });
            assert_eq!(actual, expected);
        }
    }
}

fn geometry() {
    #[repr(align(16))]
    struct Vertices([f32; 256]);
    let mut space = Vertices([0.0; 256]);
    let mut storage = Storage::new();
    let mut ctx = storage.context();
    ctx.pass.target.width = 128;
    ctx.pass.target.height = 64;
    ctx.vertices = Buffer {
        handle: 4,
        address: 0x300000,
        size: 1024,
        cpu: space.0.as_mut_ptr().cast(),
    };
    let quad = Quad {
        x: 0.,
        y: 0.,
        width: 128.,
        height: 64.,
        u0: 0.,
        v0: 0.,
        u1: 1.,
        v1: 1.,
        rgba: [1., 0.5, 0.25, 1.],
    };
    // SAFETY: All three mappings are disjoint and stationary. The solid
    // pipeline accepts absent constants and no bound textures.
    assert!(unsafe { geometry::draw_quad(&mut ctx, 0, quad, Inputs::default(), 42, 0) });
    let v = space.0.as_chunks::<8>().0;
    assert_eq!((v[0][0], v[0][1], v[1][0], v[1][1]), (-1., 1., 1., 1.));
    assert_eq!((v[2][0], v[2][1], v[2][2], v[2][3]), (1., -1., 1., 1.));
    assert_eq!(v[0].map(f32::to_bits), v[3].map(f32::to_bits));
    assert_eq!(v[2].map(f32::to_bits), v[4].map(f32::to_bits));
    assert_eq!((v[5][0], v[5][1], v[5][5], v[5][6]), (-1., -1., 0.5, 0.25));
    ctx.pass.reference(42);
    assert_eq!(
        (ctx.pass.dependency_count, ctx.pass.dependencies[0]),
        (1, 42)
    );

    let mut narrow = [[0f32; 10]; 3];
    let mut wide = [[0f32; 12]; 3];
    for i in 0..3 {
        narrow[i][0] = (i + 1) as f32;
        wide[i][0] = (i + 7) as f32;
    }
    wide[1][10] = 0.5;
    let order16 = [2u16, 0, 1];
    let order32 = [1u32, 2, 0];
    let full = Span {
        data: wide.as_ptr().cast(),
        bytes: size_of_val(&wide),
        offset: 0,
    };
    let mut compact = Span {
        data: narrow.as_ptr().cast(),
        bytes: size_of_val(&narrow),
        offset: 0,
    };
    let i16 = Span {
        data: order16.as_ptr().cast(),
        bytes: size_of_val(&order16),
        offset: 0,
    };
    let mut i32 = Span {
        data: order32.as_ptr().cast(),
        bytes: size_of_val(&order32),
        offset: 0,
    };
    let mut address = 0;
    let narrow_mesh = Mesh {
        with_uv: false,
        first: 0,
        count: 3,
        index_width: 2,
    };
    let wide_mesh = Mesh {
        with_uv: true,
        first: 0,
        count: 3,
        index_width: 4,
    };
    // SAFETY: The retained inputs are immutable and disjoint from space.
    // Short spans advertise only their readable prefix. The enormous
    // reservation is checked before inspecting any input spans.
    unsafe {
        assert!(matches!(
            geometry::stage_mesh(&mut ctx, compact, narrow_mesh, i16, &mut address),
            Stage::Staged
        ));
        let out = &space.0[((address - ctx.vertices.address) / 4) as usize..];
        assert_eq!(
            (out[0], out[12], out[24], out[10], out[23]),
            (3., 1., 2., 0., 0.)
        );
        assert!(matches!(
            geometry::stage_mesh(&mut ctx, full, wide_mesh, i32, &mut address),
            Stage::Staged
        ));
        let out = &space.0[((address - ctx.vertices.address) / 4) as usize..];
        assert_eq!((out[0], out[10], out[12], out[24]), (8., 0.5, 9., 7.));
        assert!(matches!(
            geometry::stage_mesh(
                &mut ctx,
                full,
                Mesh {
                    with_uv: true,
                    first: 1,
                    count: 2,
                    index_width: 0
                },
                Span::default(),
                &mut address
            ),
            Stage::Staged
        ));
        let out = &space.0[((address - ctx.vertices.address) / 4) as usize..];
        for (actual, expected) in out[..24].iter().zip(wide[1..].as_flattened()) {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        let position = ctx.pass.vertex_bytes;
        i32.bytes -= 1;
        assert!(matches!(
            geometry::stage_mesh(&mut ctx, full, wide_mesh, i32, &mut address),
            Stage::Invalid
        ));
        compact.bytes -= 1;
        assert!(matches!(
            geometry::stage_mesh(&mut ctx, compact, narrow_mesh, i16, &mut address),
            Stage::Invalid
        ));
        assert_eq!(ctx.pass.vertex_bytes, position);
        assert!(matches!(
            geometry::stage_mesh(
                &mut ctx,
                full,
                Mesh {
                    with_uv: true,
                    first: 0,
                    count: usize::MAX,
                    index_width: 2
                },
                i16,
                &mut address
            ),
            Stage::NoSpace
        ));
    }
}

fn desktop_inputs() {
    let target = Bitmap {
        base: null_mut(),
        pitch: 7680,
        length: 0,
        width: 1920,
        height: 1080,
        format: 80,
    };
    let mut alpha = Coverage {
        base: core::ptr::without_provenance(0x18000),
        pitch: 256,
        length: 16384,
    };
    let mut input = DesktopInput::default();
    let plan = |input: &mut DesktopInput, source, coverage, width| {
        let area = Layer {
            x: 0,
            y: 0,
            width,
            height: target.height,
        };
        // SAFETY: The planner only compares addresses and writes the separate
        // input record. These synthetic pointers are never dereferenced.
        unsafe { pectin_test_desktop_input(input, source, coverage, target, area) }
    };
    let source = Bitmap {
        base: core::ptr::without_provenance_mut(0x10000),
        pitch: 512,
        length: 65536,
        width: 128,
        height: 64,
        format: 551,
    };
    for format in 0..600 {
        for pitch in 1024..1032 {
            let source = Bitmap {
                pitch,
                format,
                ..source
            };
            let byte = matches!(format, 1 | 10 | 11);
            let xr = matches!(format, 550 | 551 | 554 | 555);
            let half = format == 115;
            let supported = byte
                || (half && pitch % 8 == 0)
                || ((xr || matches!(format, 80 | 81)) && pitch % 4 == 0);
            assert_eq!(plan(&mut input, source, alpha, 1920), supported);
            if !supported {
                continue;
            }
            let planar = matches!(format, 550 | 551);
            assert_eq!(input.alpha_offset, if planar { 32768 } else { 0 });
            assert_eq!((input.flags, input.alpha_pitch), (u32::from(planar), 256));
            assert_eq!(
                input.pitch as usize,
                pitch
                    / if byte {
                        1
                    } else if half {
                        8
                    } else {
                        4
                    }
            );
            assert_eq!(
                input.pipeline,
                if byte {
                    4
                } else if half {
                    2
                } else if xr {
                    3
                } else {
                    1
                }
            );
            let empty = Coverage {
                base: null(),
                pitch: 0,
                length: 0,
            };
            assert_eq!(plan(&mut input, source, empty, 1920), !planar);
        }
    }
    alpha.base = core::ptr::without_provenance(0x4010000);
    assert!(plan(&mut input, source, alpha, 1920));
    assert_eq!(input.alpha_offset, 0);
    assert!(!plan(&mut input, source, alpha, 3));
}

fn output() {
    let mut target = Target {
        address: 0xffffff00,
        width: 16,
        height: 4,
        pitch: 64,
        ..Target::default()
    };
    assert!(target.valid());
    assert!(!target.same_storage(&Target {
        handle: 1,
        ..target
    }));
    let next = Target {
        pitch: 68,
        ..target
    };
    assert!(!target.same_storage(&next) && !next.valid());
    assert!(!target.same_storage(&Target {
        width: 15,
        ..target
    }));
    assert!(!target.same_storage(&Target {
        height: 3,
        ..target
    }));
    target.pitch = 60;
    assert!(!target.valid());
    target.pitch = 1 << 20;
    target.height = 1;
    assert!(!target.valid());
    target.pitch = 64;
    target.width = (1 << 32) + 1;
    assert!(!target.valid());
    let mut pass = DesktopPass::default();
    let bitmap = Bitmap {
        base: null_mut(),
        pitch: 0,
        length: 0,
        width: 32,
        height: 32,
        format: 0,
    };
    let area = Layer {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
    let clip = Clip {
        left: 32,
        top: 0,
        right: 64,
        bottom: 32,
    };
    // SAFETY: Fully clipped layers accept a null input and an inactive pass.
    assert!(unsafe { pectin_test_desktop_draw(&mut pass, bitmap, 1, 2, null(), 3, 4, area, clip) });
    assert!(!pass.active);
}

fn record_revision() {
    let mut storage = Storage::new();
    for d0 in [false, true] {
        let mut ctx = storage.context();
        ctx.draw_index_record = d0;
        ctx.pass.target.width = 64;
        ctx.pass.target.height = 64;
        let draw = Draw {
            pipe: 1,
            layout: &Layout::QUAD,
            vertex: 0x300000,
            bindings: Inputs {
                constants: CONSTANTS.as_ptr(),
                storage: [10, 11, 12],
            },
            ..Draw::default()
        };
        // SAFETY: The generated quad uses the static constants and layout.
        // The record and attributes are written to the live indirect mapping.
        let address = unsafe { commands::shader_state(&mut ctx, &draw) }.expect("quad state");
        let record = &storage.data[((address - ctx.indirect.address) / 4) as usize..];
        assert_ne!(record[0] & (1 << if d0 { 12 } else { 8 }), 0);
        assert_ne!(record[0] & (1 << if d0 { 15 } else { 12 }), 0);
        assert_ne!(record[0] & (1 << if d0 { 21 } else { 18 }), 0);
        assert_eq!(record[0] & (1 << if d0 { 18 } else { 15 }), 0);
        assert_eq!((record[0] >> 24, record[8]), (8, draw.vertex));
    }
}

pub(super) fn run() {
    record_revision();
    output();
    desktop_inputs();
    mesh_input();
    geometry();
    pass();
    textures();
    compute();
    for width in [0, 2, 4] {
        draw(width);
    }
    report(c"PASS V3D render passes, arrays, indices, shader records, compute uniforms, UIF textures and capacity checks");
}
