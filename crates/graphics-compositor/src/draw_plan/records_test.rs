//! Native mf_draw bytes and picture keys from draw_plan_parity.c at df9f083f.
#![allow(
    unsafe_code,
    reason = "project the aligned native prefix and inspect initialized mapped bytes"
)]

use crate::draw_plan::{Bindings, Pixels, Plan, Progress, Record, Sample};
use crate::geometry::Rect;
use crate::picture::tests::hash_bytes;
use crate::pipeline::Pipeline;
use crate::stage::Raster;
use crate::storage::Handle;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

// The V3D writer lends the compositor a zeroed mf_draw. Check every byte,
// including padding and the 3D fields after the 1,008-byte 2D prefix.
#[repr(C, align(8))]
struct Native([u8; 1360]);

const _: () = {
    assert!(size_of::<Native>() == 1360 && align_of::<Native>() == 8);
    assert!(core::mem::offset_of!(Native, 0) == 0);
};

impl Native {
    fn word(&mut self, at: usize, value: u32) {
        self.0[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }

    fn pointer(&mut self, at: usize, handle: Handle) {
        let value = handle.map_or(0, |pointer| pointer.addr().get());
        self.0[at..at + 8].copy_from_slice(&value.to_ne_bytes());
    }

    fn expected(bindings: &Bindings, flags: Option<u32>) -> Self {
        let mut out = Self([0; 1360]);
        out.pointer(0, bindings.pipeline);
        out.pointer(8, bindings.vertex);
        out.word(20, 40);
        out.word(28, 8);
        out.word(32, 24);
        out.word(88, 3);
        out.word(92, bindings.count);
        out.pointer(104, bindings.params);
        out.word(164, 2048);
        out.word(972, 1024_f32.to_bits());
        out.word(976, 769_f32.to_bits());
        out.0[980] = 1;
        if let Some(flags) = flags {
            out.pointer(112, bindings.textures[0]);
            out.pointer(120, bindings.textures[1]);
            out.word(168, bindings.texture_offsets[0]);
            out.word(172, bindings.texture_offsets[1]);
            if bindings.tiled.is_some() {
                out.pointer(192, bindings.tiled);
                out.0[200..202].fill(1);
                out.word(960, 1);
            }
            out.word(984, u32::MAX);
            out.word(988, 5);
            out.word(992, 992);
            out.word(996, 730);
            if flags & 8 != 0 {
                out.0[1000..1007].copy_from_slice(&[1, 1, 2, 3, 4, 5, 6]);
            }
            out.0[1007] = (flags & 4) as u8;
        } else {
            out.word(992, 1024);
            out.word(996, 769);
        }
        out
    }

    fn write(&mut self, bindings: &Bindings, raster: Option<&Raster>) {
        self.0.fill(0);
        let pointer = self.0.as_mut_ptr().cast::<Record>();
        // SAFETY: The aligned zeroed prefix holds a valid Record. Write each
        // field in place to keep native padding initialized for the comparison.
        unsafe { (*pointer).write(bindings, raster) };
    }

    fn check(
        &mut self,
        bindings: &Bindings,
        raster: Option<&Raster>,
        flags: Option<u32>,
    ) -> &Record {
        self.write(bindings, raster);
        let pointer = self.0.as_ptr().cast::<Record>();
        assert_eq!(self.0, Self::expected(bindings, flags).0);
        // SAFETY: The initialized prefix remains borrowed from self until the next draw.
        unsafe { &*pointer }
    }
}

pub(crate) fn scanout_bytes(bindings: &Bindings) -> [u8; 1360] {
    let mut native = Native([0; 1360]);
    native.write(bindings, None);
    native.0
}

fn expected_hash(
    key: u64,
    tiled: bool,
    flags: u32,
    count: u32,
    vertices: &[u8],
    params: &[u8],
    pixels: &[u8],
) -> u64 {
    let packed = flags & 1 != 0;
    let gpu = flags & 2 != 0;
    let custom = flags & 8 != 0;
    // A tile read, a cached or two-plane CPU source, and a GPU source
    // missing either cleanliness or a generation all disable reuse.
    if tiled || (packed && flags & (4 | 16) != 0) || (gpu && flags & (16 | 32) != 0) {
        return 0;
    }
    let header = [
        key,
        u64::from(flags & 4),
        0xffff_ffff_0000_0005,
        992 << 32 | 730,
        u64::from(count),
        u64::from(custom),
    ];
    let mut hash = hash_bytes(19, header.map(u64::to_ne_bytes).as_flattened());
    if custom {
        let factors = [1_i32, 2, 3, 4, 5, 6];
        hash = hash_bytes(hash, factors.map(i32::to_ne_bytes).as_flattened());
    }
    if packed {
        for row in pixels.as_chunks::<16>().0 {
            hash = hash_bytes(hash, &row[..12]);
        }
    }
    if gpu {
        let source = [7_u64, 4096, 32, 0x0076_5432_1098];
        hash = hash_bytes(hash, source.map(u64::to_ne_bytes).as_flattened());
    }
    hash_bytes(hash_bytes(hash, vertices), params)
}

#[test]
fn draws() {
    let mut objects = [0_u8; 6];
    let [pipeline, tile, vertex, params, first, second] =
        objects.each_mut().map(|p| Some(NonNull::from(p).cast()));
    let mut bindings = Bindings {
        pipeline,
        vertex,
        params,
        vertex_offset: 120,
        param_offset: 2048,
        width: 1024,
        height: 769,
        count: 6,
        ..Bindings::default()
    };
    let mut native = Native([0xcd; 1360]);
    native.check(&bindings, None, None);

    let vertices = [0x7b; 360];
    let parameters: [u8; 3072] = core::array::from_fn(|i| (i + i / 1024) as u8);
    let pixels: [u8; 48] = core::array::from_fn(|i| (i + 1) as u8);
    let vertex_map = vertices.map(MaybeUninit::new);
    let parameter_map = parameters.map(MaybeUninit::new);
    let packed_map = pixels.map(MaybeUninit::new);
    let mut progress = Progress::default();
    let (mut ops, mut used_vertices, mut used_params, mut draws) = (0, 0, 0, 0);
    for op in 0..24 {
        for target in 0..=16 {
            for flags in 0..64_u32 {
                let raster = Raster {
                    status: 2,
                    hardware_blend: (flags & 1) as i32,
                    shader_blend: (flags & 2) as i32,
                    disabled: flags & 4,
                    triangles: 1 + flags % 3,
                    custom: i32::from(flags & 8 != 0),
                    factors: [1, 2, 3, 4, 5, 6],
                    ..Raster::default()
                };
                let p = Pipeline {
                    op,
                    target,
                    hardware_blend: flags & 1,
                    shader_blend: flags & 2,
                    taps: 4,
                    inputs: [16, 32].map(|bit| if flags & bit != 0 { 10 } else { 0 }),
                    ..Pipeline::default()
                };
                let wide = flags & 1 != 0;
                let cropped = flags & 2 != 0;
                let prior = if flags & 4 != 0 { 1 << 14 } else { 1 };
                let textures = u64::from(flags & 1) << 47 | u64::from(flags & 2) << 52;
                let blocks = (flags & 3).count_ones();
                let plan = Plan::new(&p, &raster, textures, blocks, wide, cropped, prior);
                let key = p.key();
                let tiled = op == 14 && flags & 6 == 2;
                let opaque = flags & (1 | 2 | 4 | 16 | 32) == 0
                    && !matches!(target, 4 | 8 | 9)
                    && matches!(op, 0 | 1 | 19);
                let full_key =
                    key | textures | u64::from(target == 5 && wide) << 44 | u64::from(tiled) << 46;
                let param_bytes = 1024 * (1 + blocks);
                assert_eq!((plan.picture_key(), plan.pipeline_key), (key, full_key));
                assert_eq!(
                    (plan.param_bytes, plan.vertex_bytes),
                    (param_bytes, raster.triangles * 120)
                );
                assert_eq!((plan.tiled, plan.opaque), (tiled, opaque));

                bindings.tiled = if plan.tiled { tile } else { None };
                bindings.count = if wide { 3 } else { 3 * raster.triangles };
                bindings.clip = Rect {
                    x0: -1,
                    y0: 5,
                    x1: 992,
                    y1: 730,
                };
                bindings.textures = [
                    if wide { first } else { None },
                    if cropped { second } else { None },
                ];
                bindings.texture_offsets = [(flags & 1) * 64, (flags & 2) * 192];
                native.0.fill(0xcd);
                let record = native.check(&bindings, Some(&raster), Some(flags));
                let mut sources = [Sample::default(); 2];
                let mut packed: [&[MaybeUninit<u8>]; 2] = [&[], &[]];
                if wide {
                    packed[0] = &packed_map;
                    sources[0] = Sample {
                        width: 3,
                        height: 3,
                        pitch: 16,
                        cached: flags & 16 != 0,
                        format: if flags & 4 != 0 { 15 } else { 0 },
                        ..Sample::default()
                    };
                }
                if cropped {
                    sources[1] = Sample {
                        handle: 7,
                        va: 4096,
                        offset: 32,
                        clean: flags & 32 == 0,
                        generation: if flags & 16 != 0 { 0 } else { 0x0076_5432_1098 },
                        ..Sample::default()
                    };
                }
                let data = Pixels {
                    vertices: &vertex_map[..record.vertex_bytes()],
                    params: &parameter_map[..plan.param_bytes()],
                    packed,
                    sources: &sources,
                };
                let actual = plan.picture(19, record, &raster, data, |hash, bytes| {
                    // SAFETY: All three fixture mappings initialize every byte.
                    hash_bytes(hash, unsafe { bytes.assume_init_ref() })
                });
                let expected = expected_hash(
                    key,
                    tiled,
                    flags,
                    bindings.count,
                    &vertices[..bindings.count as usize * 40],
                    &parameters[..param_bytes as usize],
                    &pixels,
                );
                assert_eq!(actual, expected);

                let first_blur = op == 14 && ops & (1 << op) == 0;
                assert_eq!(
                    progress.record(op as u32, bindings.count, plan.param_bytes),
                    first_blur
                );
                ops |= 1 << op;
                used_vertices += 40 * bindings.count;
                used_params += param_bytes;
                draws += 1;
                assert_eq!((progress.ops, progress.draws), (ops, draws));
                assert_eq!(progress.stream_bytes(), (used_vertices, used_params));
            }
        }
    }
}
