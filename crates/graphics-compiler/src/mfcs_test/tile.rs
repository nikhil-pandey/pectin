//! The 13 QuartzCore tile captures, in the order used by tile_capture.m
//! and tests/graphics/mfcs/tile_cases.h at 940121e7.
use super::{Run, compute::Compute, device::Buffer, dump, message, mfcs::half, path, read};
use crate::compiler_ffi::Bindings;
use crate::pass::Texture;
use crate::pass_ffi::Buffer as Binding;
use core::ffi::CStr;
use pectin_graphics_layout::image::decode_half;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;
const SLOTS: u32 = 128;
const TILE: u32 = 32;

#[derive(Clone, Copy)]
enum Kind {
    Downsample(u32),
    Blur { taps: u32, horizontal: bool },
    Luma,
}

use Kind::{Blur, Downsample, Luma};

const CASES: [(&CStr, Kind, u32); 13] = [
    (c"tile_downsample_1", Downsample(1), 32),
    (c"tile_downsample_2", Downsample(2), 16),
    (c"tile_downsample_4", Downsample(4), 8),
    (c"tile_downsample_8", Downsample(8), 4),
    (
        c"tile_simd_blur_5",
        Blur {
            taps: 5,
            horizontal: true,
        },
        32,
    ),
    (
        c"tile_simd_blur_7",
        Blur {
            taps: 7,
            horizontal: false,
        },
        32,
    ),
    (
        c"tile_simd_blur_11",
        Blur {
            taps: 11,
            horizontal: true,
        },
        32,
    ),
    (
        c"tile_simd_blur_15",
        Blur {
            taps: 15,
            horizontal: false,
        },
        32,
    ),
    (
        c"tile_simd_blur_19",
        Blur {
            taps: 19,
            horizontal: true,
        },
        32,
    ),
    (
        c"tile_simd_blur_23",
        Blur {
            taps: 23,
            horizontal: false,
        },
        32,
    ),
    (
        c"tile_simd_blur_27",
        Blur {
            taps: 27,
            horizontal: true,
        },
        32,
    ),
    (c"tile_average_luma", Luma, 16),
    (c"tile_average_luma_quad", Luma, 8),
];

fn pattern(width: u32, height: u32, seed: u32) -> Vec<u8> {
    (0..width * height * 4)
        .flat_map(|i| {
            let value = ((i + seed * 7919).wrapping_mul(2654435761) >> 20) & 0x3ff;
            let factor = if i % 4 == 3 { 1. } else { 2. };
            half(factor * value as f32 / 1024.).to_ne_bytes()
        })
        .collect()
}

fn texture(buffer: &Buffer, width: u32, height: u32) -> Texture {
    let (handle, va) = buffer.address();
    Texture {
        handle,
        va,
        width,
        height,
        pitch: width * 8,
        pixel_format: 115,
        ..Texture::default()
    }
}

impl Kind {
    fn compare(self, run: &mut Run, name: &str, got: &[u8], reference: Option<Vec<u8>>) -> bool {
        dump(b"tile", name.as_bytes(), b"out", got);
        let mut worst = 0.;
        let mut bad = 0;
        let expected = reference.filter(|bytes| bytes.len() == got.len());
        if let Some(bytes) = &expected {
            let decode = |bytes: &[u8]| {
                if matches!(self, Luma) {
                    f32::from_ne_bytes(bytes.try_into().unwrap())
                } else {
                    decode_half(u16::from_ne_bytes(bytes.try_into().unwrap()))
                }
            };
            let width = if matches!(self, Luma) { 4 } else { 2 };
            for (i, (a, r)) in got
                .chunks_exact(width)
                .zip(bytes.chunks_exact(width))
                .enumerate()
            {
                let (a, r) = (decode(a), decode(r));
                // Each blur tap rounds the sum at half precision. Luminance
                // uses floating-point sums in a different reduction order.
                let limit = match self {
                    Luma => 1e-3 + 1e-3 * r.abs(),
                    Blur { taps, .. } => 1e-3 + (taps + 2) as f32 * 4.8828125e-4 * r.abs().max(1.),
                    Downsample(_) => 1e-3 + 2e-3 * r.abs(),
                };
                let error = (a - r).abs();
                if error > worst {
                    worst = error;
                }
                if error > limit {
                    if bad < 4 {
                        println!("  {name} value {i}: V3D {a}, Apple {r}");
                    }
                    bad += 1;
                }
            }
        }
        let matched = expected.is_some() && bad == 0;
        check!(run, matched, "{name}: {bad} values differ from Apple's GPU");
        if matched {
            println!("  {name}: matches Apple's GPU (worst difference {worst})");
        }
        matched
    }
}

pub(super) fn run(run: &mut Run, directory: &CStr) {
    let (mut made, mut same) = (0, 0);
    let original = pattern(WIDTH, HEIGHT, 0);
    let source = pattern(WIDTH + 64, HEIGHT + 64, 1);
    for (kernel, kind, side) in CASES {
        let name = kernel.to_str().unwrap();
        let file = |suffix: &[u8]| {
            path::<1100>(directory, &[b"tile/", kernel.to_bytes(), suffix].concat())
        };
        let filename = file(b".bc");
        let Some(code) = read(&filename) else {
            println!(
                "  (skipping tile functions: no {})",
                filename.to_string_lossy()
            );
            break;
        };
        let Some(pipeline) = Compute::make(run, (kernel, &code)) else {
            continue;
        };
        check!(
            run,
            pipeline.info().tile_rt_mask() == 1,
            "{name}: no tile render target"
        );
        drop(code);
        made += 1;
        let (width, height) = if let Downsample(factor) = kind {
            (WIDTH / factor + 3, HEIGHT / factor + 5)
        } else {
            (WIDTH + 64, HEIGHT + 64)
        };
        let mut attachment = run
            .buffer(WIDTH * HEIGHT * 8, c"tile_att")
            .expect("tile attachment");
        let mut output = run
            .buffer(width * height * 8, c"tile_out")
            .expect("tile output");
        let mut destination = run.buffer(SLOTS * 8, c"tile_dst").expect("tile luma");
        attachment.write(&original);
        if matches!(kind, Blur { .. }) {
            output.write(&source);
        } else {
            output.fill(0);
        }
        destination.write(&(-1f32).to_ne_bytes().repeat((SLOTS * 2) as usize));

        let mut bindings = Bindings::empty();
        bindings.set_texture(15, texture(&attachment, WIDTH, HEIGHT));
        bindings.imageblock(TILE, TILE);
        if !matches!(kind, Luma) {
            bindings.set_texture(0, texture(&output, width, height));
        }
        let edr = half(1.5);
        let offset = [3u16, 5];
        let size = [(WIDTH - 6) as u16, (HEIGHT - 4) as u16, 3, 0];
        let mut weights = [0u16; 32];
        let uniforms;
        match kind {
            Downsample(_) => {
                bindings.set_buffer(9, Binding::upload(offset.as_ptr().cast(), 4));
                bindings.set_buffer(6, Binding::upload((&raw const edr).cast(), 2));
            }
            Blur { taps, horizontal } => {
                let (x, y) = if horizontal { (32, 0) } else { (0, 32) };
                uniforms = [2u16, 3, x, y, horizontal.into(), edr];
                for i in 0..taps {
                    weights[i as usize] = half((i + 1) as f32 / (taps * (taps + 1) / 2) as f32);
                }
                bindings.set_buffer(0, Binding::upload(uniforms.as_ptr().cast(), 12));
                bindings.set_buffer(1, Binding::upload(weights.as_ptr().cast(), taps * 2));
            }
            Luma => {
                bindings.set_buffer(0, Binding::upload(size.as_ptr().cast(), 8));
                bindings.set_buffer(2, destination.binding(0, SLOTS * 8));
            }
        }
        let mut error = [0; 512];
        // SAFETY: Each kind initializes exactly the declared uploads.
        // All three mappings and stack records live through dispatch.
        let ok = unsafe {
            pipeline.dispatch(
                &bindings,
                [WIDTH / TILE, HEIGHT / TILE, 1],
                [side, side, 1],
                None,
                &mut error,
            )
        };
        check!(run, ok, "{name}: dispatch: {}", message(&error));
        if ok && run.hardware {
            let reference = read(&file(b".ref"));
            let result = match kind {
                Downsample(_) => &output,
                Blur { .. } => &attachment,
                Luma => &destination,
            };
            // SAFETY: Each possible result BO was fully initialized and
            // the preceding synchronous dispatch has completed.
            let bytes = unsafe { result.bytes() };
            same += usize::from(kind.compare(run, name, bytes, reference));
        }
        drop(attachment);
        drop(output);
        drop(destination);
        drop(pipeline);
    }
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!(
        "  tile functions: {made} of {} translated{suffix}",
        CASES.len()
    );
    if run.hardware && same == CASES.len() {
        println!("  tile functions: all match Apple's GPU");
    }
}
