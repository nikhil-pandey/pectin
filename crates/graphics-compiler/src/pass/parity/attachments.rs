//! Attachment validation, surface arguments and rejection order at 3c9b1d9.
use super::{Geometry, SIZES, check};
use crate::pass::{Attachment, Formats, Pass, Status, Target};
use pectin_graphics_layout::image::format::*;

fn zs_format(depth: u32) -> u8 {
    let format = match depth {
        250 => D16,
        252 | 260 => D32F,
        _ => D24S8,
    };
    format as u8
}

fn pitch(width: u32, height: u32, combined: bool) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let size = Geometry.uif_size(width, height, S8);
    let row = size.wrapping_add(height).wrapping_sub(1) / height;
    let minimum = if combined {
        width.wrapping_mul(4)
    } else {
        width
    };
    let plane = row.max(minimum).wrapping_add(63) & !63;
    if combined {
        plane.wrapping_mul(2)
    } else {
        plane
    }
}

type Expected = (Target, String);

fn skipped(status: Status, message: String) -> Expected {
    (
        Target {
            status,
            ..Target::default()
        },
        message,
    )
}

fn depth_stencil(ps: &Pass, a: &Attachment, stencil: bool) -> Expected {
    if a.pixel_format == 0 || (a.load != 1 && a.store == 0) {
        return skipped(Status::Unused, String::new());
    }
    let name = if stencil { "stencil" } else { "depth" };
    let combined = a.pixel_format == 260;
    let fmt = if stencil {
        S8
    } else if a.pixel_format == 250 {
        D16
    } else {
        D32F
    };
    let required = if stencil {
        253
    } else if fmt == D16 {
        250
    } else {
        252
    };
    if !combined && a.pixel_format != required {
        return skipped(
            Status::DepthStencilFormat,
            format!(
                "{name} attachment format {} does not support load/store",
                a.pixel_format
            ),
        );
    }
    let scale = if ps.samples == 4 { 2 } else { 1 };
    let row = if combined { a.pitch / 2 } else { a.pitch };
    let image = u64::from(a.pitch) * u64::from(a.height) * u64::from(scale);
    let end = u64::from(a.offset) + image + u64::from(ps.layers - 1) * u64::from(a.layer_stride);
    let w = a.width.wrapping_mul(scale);
    let h = a.height.wrapping_mul(scale);
    if a.handle == 0
        || a.va == 0
        || a.width < ps.width
        || a.height < ps.height
        || a.offset & 15 != 0
        || row & 15 != 0
        || (combined
            && (a.pitch & 127 != 0
                || a.offset & 63 != 0
                || a.layer_stride & 63 != 0
                || a.pitch < pitch(w, h, true)))
        || (stencil
            && !combined
            && (a.offset & 63 != 0 || a.layer_stride & 63 != 0 || a.pitch < pitch(w, h, false)))
        || u64::from(row)
            < u64::from(scale)
                * u64::from(a.width)
                * u64::from(Geometry.cpp(if combined { D32F } else { fmt }))
        || end > u64::from(u32::MAX)
        || end > u64::from(u32::MAX) + 1 - u64::from(a.va)
        || (ps.layers > 1 && (a.layer_stride & 15 != 0 || u64::from(a.layer_stride) < image))
    {
        return skipped(
            Status::DepthStencilMemory,
            format!("{name} attachment has invalid GPU memory or layout"),
        );
    }
    (
        Target {
            bytes: end as u32,
            format: fmt as u8,
            pitch: row,
            offset: a.offset
                + if stencil && combined {
                    (image / 2) as u32
                } else {
                    0
                },
            width: if stencil { w } else { a.width },
            height: if stencil { h } else { a.height },
            load: u8::from(a.load == 1),
            store: a.store != 0,
            layer_stride: a.layer_stride,
            status: Status::Ready,
        },
        String::new(),
    )
}

fn color(ps: &Pass, a: &Attachment, i: u32) -> Expected {
    let scale = if ps.samples == 4 { 2 } else { 1 };
    let format = match a.pixel_format {
        0 => return skipped(Status::Unused, String::new()),
        10 => R8_UNORM,
        55 => R32F,
        70 => RGBA8_UNORM,
        115 => RGBA16F,
        554 => BGR10_XR,
        pf => {
            return skipped(
                Status::Unsupported,
                format!("colour attachment {i}: pixel format {pf} is not supported"),
            );
        }
    };
    if format == BGR10_XR && (i != 0 || ps.samples != 1) {
        return skipped(
            Status::Xr,
            "BGR10_XR requires single-sample colour 0".into(),
        );
    }
    if a.handle == 0 || a.va == 0 {
        return skipped(
            Status::NoMemory,
            format!("colour attachment {i} has no GPU memory"),
        );
    }
    if a.pitch & 15 != 0
        || a.offset & 15 != 0
        || a.pitch
            < a.width
                .wrapping_mul(scale)
                .wrapping_mul(Geometry.cpp(format))
    {
        return skipped(
            Status::Alignment,
            format!(
                "colour attachment {i} is misaligned for the tile buffer (offset {}, pitch {})",
                a.offset, a.pitch
            ),
        );
    }
    if ps.layers > 1
        && (a.layer_stride & 15 != 0 || a.layer_stride < a.pitch.wrapping_mul(a.height))
    {
        return skipped(
            Status::LayerStride,
            format!(
                "colour attachment {i}: slices {} bytes apart, misaligned for the tile buffer",
                a.layer_stride
            ),
        );
    }
    let stride = if ps.layers > 1 { a.layer_stride } else { 0 };
    (
        Target {
            bytes: a
                .pitch
                .wrapping_mul(a.height)
                .wrapping_mul(scale)
                .wrapping_add((ps.layers - 1).wrapping_mul(stride)),
            layer_stride: stride,
            format: format as u8,
            offset: a.offset,
            width: a.width,
            height: a.height,
            pitch: a.pitch,
            load: if a.load == 1 {
                1
            } else if a.load == 2 {
                2
            } else {
                0
            },
            store: a.store != 0,
            status: Status::Ready,
        },
        String::new(),
    )
}

fn resolve(ps: &Pass, a: &Attachment, i: u32, format: u8) -> Expected {
    let cpp = Geometry.cpp(format.into());
    if a.resolve_handle != 0 {
        if ps.samples != 4 {
            return skipped(
                Status::SingleSampleResolve,
                format!("colour attachment {i}: a resolve texture for a single-sampled attachment"),
            );
        }
        if !Geometry.resolvable(format.into()) {
            return skipped(
                Status::Unresolvable,
                format!(
                    "colour attachment {i}: pixel format {} cannot be resolved (V3D's tile buffer averages 8-bit and 16-bit float formats only)",
                    a.pixel_format
                ),
            );
        }
        if a.resolve_va == 0
            || a.resolve_pitch & 15 != 0
            || a.resolve_offset & 15 != 0
            || a.resolve_pitch < a.width.wrapping_mul(cpp)
        {
            return skipped(
                Status::ResolveAlignment,
                format!(
                    "colour attachment {i}: resolve texture misaligned for the tile buffer (offset {}, pitch {})",
                    a.resolve_offset, a.resolve_pitch
                ),
            );
        }
        return (
            Target {
                bytes: a.resolve_pitch.wrapping_mul(a.height),
                format,
                offset: a.resolve_offset,
                width: a.width,
                height: a.height,
                pitch: a.resolve_pitch,
                store: a.resolve != 0,
                ..Target::default()
            },
            String::new(),
        );
    }
    if a.resolve != 0 {
        return skipped(
            Status::MissingResolve,
            format!("colour attachment {i}: multisample resolve without a resolve texture"),
        );
    }
    skipped(Status::Unused, String::new())
}

fn attachment(pf: u32, mode: u8) -> Attachment {
    let mut a = Attachment {
        pixel_format: pf,
        handle: 2,
        va: 0x10000,
        offset: 128,
        width: 65,
        height: 47,
        pitch: 2048,
        layer_stride: 131072,
        load: mode % 4,
        store: 1,
        resolve: mode & 1,
        resolve_va: 0x20000,
        resolve_handle: if mode < 2 { 0 } else { 3 },
        resolve_pitch: 1024,
        ..Attachment::default()
    };
    match mode {
        2 => a.handle = 0,
        3 => a.va = 0,
        4 => a.width -= 1,
        5 => a.height -= 1,
        6 => a.offset += 1,
        7 => a.offset = 16,
        8 => a.pitch = 64,
        9 => a.pitch -= 1,
        10 => a.pitch += 64,
        11 => a.layer_stride = 16,
        12 => a.layer_stride += 1,
        13 => a.va = u32::MAX,
        14 => a.resolve_va = 0,
        15 => a.resolve_pitch += 1,
        16 => a.resolve_offset += 1,
        17 => a.resolve_pitch = 16,
        18 => a.store = 0,
        19 => a.height = u32::MAX,
        20 => a.width = u32::MAX,
        21 => a.pitch = u32::MAX - 127,
        22 => a.offset = u32::MAX - 63,
        23 => a.va = u32::MAX - (a.offset + a.pitch * a.height - 1),
        24 => a.pitch = pitch(a.width, a.height, true),
        25 => a.pitch = pitch(a.width, a.height, false),
        _ => {}
    }
    a
}

pub(super) fn plans() {
    let mut plans = 0;
    let mut targets = 0;
    let mut diagnostics = 0;
    let pixels = [
        0,
        10,
        55,
        70,
        115,
        250,
        252,
        253,
        255,
        260,
        261,
        554,
        u32::MAX,
    ];
    let mut verify = |plan: &Pass, depth, stencil| {
        assert_eq!(plan.has_depth, depth != 0 && depth != 253);
        assert_eq!(plan.has_stencil, stencil != 0);
        assert_eq!(plan.zs_on, depth != 0 || stencil != 0);
        assert_eq!(plan.zs_format, zs_format(depth));
        plans += 1;
    };
    for depth in pixels {
        for stencil in pixels {
            verify(&Pass::new(65, 47, 1, 1, depth, stencil), depth, stencil);
        }
    }
    for samples in SIZES {
        for layers in SIZES {
            for pf in pixels {
                let plan = Pass::new(65, 47, samples, layers, pf, pf);
                verify(&plan, pf, pf);
                assert_eq!(plan.samples, if samples == 4 { 4 } else { 1 });
                assert_eq!(plan.layers, layers.max(1));
                let status = if samples > 1 && samples != 4 {
                    Status::Samples
                } else if layers > 256 {
                    Status::Layers
                } else if layers > 1 && samples == 4 {
                    Status::MultisampleArray
                } else {
                    Status::Ready
                };
                assert_eq!(plan.status, status);
                if status != Status::Ready {
                    continue;
                }
                for mode in 0..28 {
                    let a = attachment(pf, mode);
                    let index = if mode == 26 { 7 } else { 0 };
                    let mut compare = |actual: &Target, (expected, message): Expected, slot| {
                        assert_eq!(actual, &expected);
                        targets += 1;
                        if !message.is_empty() {
                            check(actual.diagnostic(&a, slot), &message);
                            diagnostics += 1;
                        }
                    };
                    let primary = a.color(&plan, index, &Geometry);
                    compare(&primary, color(&plan, &a, index), index);
                    if primary.status == Status::Ready {
                        compare(
                            &a.resolve(&plan, primary.format, &Geometry),
                            resolve(&plan, &a, index, primary.format),
                            index,
                        );
                    }
                    for stencil in [false, true] {
                        compare(
                            &a.depth_stencil(&plan, stencil, &Geometry),
                            depth_stencil(&plan, &a, stencil),
                            u32::from(stencil),
                        );
                    }
                }
            }
        }
    }
    println!("Matched {plans} pass plans, {targets} target records and {diagnostics} diagnostics");
}

pub(super) fn images() {
    for width in SIZES {
        for height in SIZES {
            for combined in [true, false] {
                assert_eq!(
                    Geometry.stencil_pitch(width, height, combined),
                    pitch(width, height, combined)
                );
            }
            for i in 0..4 {
                let f = if i & 1 != 0 { 2 } else { 1 };
                let layers = if i == 2 { 256 } else { 1 };
                let format = if i < 2 { S8 } else { D32F };
                let t = Geometry.scratch(width, height, f * f, layers, format as u8);
                let w = width.wrapping_mul(f);
                let h = height.wrapping_mul(f);
                let size = Geometry.uif_size(w, h, format).wrapping_add(4095) & !4095;
                assert_eq!((u32::from(t.format), t.width, t.height), (format, w, h));
                assert_eq!(t.layer_stride, if layers > 1 { size } else { 0 });
                assert_eq!(
                    t.bytes,
                    if size == 0 || layers > u32::MAX / size {
                        0
                    } else {
                        size * layers
                    }
                );
            }
        }
    }
}
