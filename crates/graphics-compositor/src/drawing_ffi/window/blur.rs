//! Cropped half-float blur timing and white-strip coverage comparisons.
use super::offline::Gpu;
use super::picture::{Picture, Texture};
use super::{entry_ffi, v3d};
use crate::drawing_ffi::Source;
use core::slice::from_ref;
use std::{print, println, vec::Vec};

const SIDE: usize = 64;

fn reference(picture: &Picture) -> [u32; SIDE * SIDE] {
    let mut result = [0; SIDE * SIDE];
    // SAFETY: Both callers supply a full 64 by 64 rectangle with one live
    // texture. The CPU reference completes all accesses before returning.
    unsafe { super::reference::draw(&mut result, SIDE, 0, picture) };
    result
}

pub(super) fn compare(name: &str, output: &[u32], expected: &[u32]) -> bool {
    let mut failures = 0;
    let mut first = None;
    for (i, (&got, &want)) in output.iter().zip(expected).enumerate() {
        if got
            .to_le_bytes()
            .into_iter()
            .zip(want.to_le_bytes())
            .any(|(a, b)| a.abs_diff(b) > 2)
        {
            first.get_or_insert((i % SIDE, i / SIDE, got, want));
            failures += 1;
        }
    }
    print!("  {:<22} {failures:5} of {:5} wrong", name, expected.len());
    if let Some((x, y, got, want)) = first {
        print!(" (first ({x},{y}): got 0x{got:08x} want 0x{want:08x})");
    }
    println!();
    failures == 0
}

impl Gpu {
    pub(super) fn blur_bench(&self) -> i32 {
        let Some(conn) = self.connection else {
            return 2;
        };
        let (Some(src), Some(dst)) = (
            self.image(c"composite", 1920, 1080, 1920 * 8, 8, 1920 * 1080 * 8),
            self.image(c"blur_dst", 64, 64, 256, 4, 64 * 256),
        ) else {
            return 2;
        };
        // SAFETY: The newly allocated mapped half-float surface has exactly
        // four channels per texel and has not yet been submitted.
        let base = unsafe { v3d::window::mapping(src.buffer) }.cast::<u16>();
        for i in 0..1920 * 1080 * 4 {
            let value = (((i * 197) ^ (i >> 7)) & 255) as f32 / 255.;
            // SAFETY: The index is within the exclusive 1080p allocation.
            unsafe { base.add(i).write(v3d::window::half(value)) };
        }
        // SAFETY: All CPU writes completed before the IOKit cache operation.
        if !unsafe { v3d::window::sync(self.device, src.buffer) } {
            return 2;
        }
        let source = Source {
            fmt: 6,
            normalized: 1,
            linear: 1,
            clean: 1,
            ..src.surface
        };
        let texture = Texture {
            base: base.cast(),
            width: 1920,
            height: 1080,
            pitch: 1920 * 8,
            format: 6,
            normalized: 1,
            linear: 1,
            ..Texture::default()
        };
        let mut picture = Picture {
            x1: 64,
            y1: 64,
            color: [1.; 4],
            op: 14,
            textures: [Some(&texture), None],
            blur_taps: 4,
            blur_sym: 2,
            blur_edr: 1.,
            ..Picture::default()
        };
        for i in 0..4 {
            picture.blur_off[i * 2] = (i as f32 + 0.375) / 1920.;
            picture.blur_off[i * 2 + 1] = (3.125 - i as f32) / 1080.;
            picture.blur_w[i] = 0.0625;
        }

        let mut passed = true;
        for scale in [1, 2, 4] {
            for edge in 0..2 {
                let span = (64 * scale) as f32;
                let (u, v) = if edge == 0 {
                    (761., 523.)
                } else {
                    (-5., 1080. - span + 8.)
                };
                picture.uv[0] = [u / 1920., v / 1080., (u + span) / 1920., (v + span) / 1080.];
                let expected = reference(&picture);
                let mut times = [0; 101];
                for i in -8..101 {
                    if i == 0 {
                        v3d::window::reset_metrics();
                    }
                    let before = v3d::now_ns();
                    // SAFETY: Both images stay mapped and only slot zero is active.
                    if unsafe { picture.encode(conn, &dst.surface, from_ref(&source)) } == 0 {
                        return 2;
                    }
                    entry_ffi::flush_shared();
                    if i >= 0 {
                        times[i as usize] = v3d::now_ns().wrapping_sub(before);
                    }
                }
                let metrics = v3d::window::metrics();
                times.sort_unstable();
                println!(
                    "blur {scale}x {edge}: p50 {:.1} us, p95 {:.1} us, {} TFUs (avg {:.1} us)",
                    times[50] as f64 / 1000.,
                    times[95] as f64 / 1000.,
                    metrics.transfers,
                    metrics.transfer_ns as f64 / 101000.
                );
                // SAFETY: All 64 by 64 output pixels have been drawn and
                // synchronized. The slice is dropped before the next draw.
                let output = unsafe {
                    core::slice::from_raw_parts(
                        v3d::window::mapping(dst.buffer).cast::<u32>(),
                        SIDE * SIDE,
                    )
                };
                passed &= compare("cropped half blur", output, &expected);
            }
        }
        (!passed).into()
    }

    pub(super) fn coverage_test(&self) -> i32 {
        (!self.coverage_grid(64, 64) || !self.coverage_grid(448, 128)).into()
    }

    fn coverage_grid(&self, width: u32, height: u32) -> bool {
        let Some(dst) = self.image(c"coverage", 64, 64, 256, 4, 64 * 256) else {
            return false;
        };
        let (p, q) = (width + 1, height + 1);
        let (w, h) = (width as f32, height as f32);
        let mut passed = true;
        for end in [57, 45, 33] {
            let mut table = Vec::new();
            if table.try_reserve_exact((p * q) as usize).is_err() {
                return false;
            }
            for y in 0..q {
                let rows = y.clamp(19, 46) - 19;
                for x in 0..p {
                    let cols = x.clamp(8, end) - 8;
                    table.push([(rows * cols) as f32; 4]);
                }
            }
            let base = table.as_ptr().cast::<u8>();
            let texture = Texture {
                base,
                width: p as i32,
                height: q as i32,
                pitch: (p * 16) as i32,
                format: 7,
                normalized: 1,
                ..Texture::default()
            };
            let source = Source {
                width: p,
                height: q,
                pitch: p * 16,
                len: p * q * 16,
                bpp: 16,
                fmt: 7,
                normalized: 1,
                cpu: base,
                ..Source::default()
            };
            let picture = Picture {
                x1: 64,
                y1: 64,
                uv: [[0., 0., 64. / w, 64. / h], [0.; 4]],
                color: [1.; 4],
                op: 15,
                inputs: [0, 6],
                textures: [Some(&texture), None],
                vb: [
                    1.6,
                    1.,
                    1.,
                    0.,
                    1. / w,
                    1. / h,
                    1.,
                    2.,
                    12.8,
                    0.4,
                    0.6,
                    0.25,
                    0.,
                    0.,
                ],
                vb_edr: 1.,
                ..Picture::default()
            };
            let hardware = self.connection.is_some();
            let trials = if hardware && width != 64 { 9 } else { 1 };
            let mut times = [0; 9];
            let mut sync_bytes = 0;
            for time in &mut times[..trials] {
                if hardware {
                    v3d::window::reset_metrics();
                }
                let before = v3d::now_ns();
                // SAFETY: The only active texture is the complete summed-area
                // table, kept alive through staging and the CPU comparison.
                if unsafe {
                    picture.encode(
                        self.connection.unwrap_or(0),
                        &dst.surface,
                        from_ref(&source),
                    )
                } == 0
                {
                    return false;
                }
                entry_ffi::flush_shared();
                *time = v3d::now_ns().wrapping_sub(before);
                if hardware {
                    sync_bytes = v3d::window::metrics().sync_bytes;
                }
            }
            if trials > 1 {
                times.sort_unstable();
                println!(
                    "coverage {width}x{height} median {:.1} us sync {} KiB",
                    times[4] as f64 / 1000.,
                    sync_bytes / 1024
                );
            }
            let center = 32 * SIDE + 32;
            let expected = reference(&picture)[center];
            let (label, measured) = if hardware {
                // SAFETY: The full output has been flushed and the center
                // pixel falls within the synchronized mapping.
                ("GPU", unsafe {
                    v3d::window::mapping(dst.buffer)
                        .cast::<u32>()
                        .add(center)
                        .read()
                })
            } else {
                ("offline", expected)
            };
            println!("coverage edge {end} reference {expected:08x} {label} {measured:08x}");
            passed &= expected == u32::MAX && measured == u32::MAX;
        }
        // SAFETY: No draw or CPU read of the destination remains active.
        unsafe { v3d::destroy_buffer(self.device, dst.buffer) };
        passed
    }
}
