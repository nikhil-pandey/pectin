//! Single-attachment pipeline and draw references from mfcs.c at 6867c23.
use super::super::*;
use pectin_graphics_layout::image::format::*;

fn target(format: u32, mut factor: u8) -> u8 {
    if matches!(format, RG11B10F | RGB565 | R8_UNORM | RG8_UNORM) && (8..=10).contains(&factor) {
        factor = u8::from(factor == 8);
    }
    [0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14, 10, 11, 12, 13]
        .get(usize::from(factor))
        .copied()
        .unwrap_or(255)
}

// tests/graphics/device_mesa.c checks these pipe_blendfactor values and
// the operation order against the same pinned Mesa headers as the driver.
fn shader(c: Color) -> Blend {
    fn factor(f: u8) -> u8 {
        const PIPE: [u8; 19] = [
            17, 1, 2, 18, 3, 19, 5, 21, 4, 20, 6, 7, 23, 8, 24, 9, 25, 10, 26,
        ];
        if f < 19 { PIPE[usize::from(f)] } else { 1 }
    }
    let f = c.factors;
    if c.blend != 0 {
        Blend {
            src_rgb: factor(f.src_rgb),
            dst_rgb: factor(f.dst_rgb),
            op_rgb: f.op_rgb,
            src_a: factor(f.src_a),
            dst_a: factor(f.dst_a),
            op_a: f.op_a,
        }
    } else {
        Blend {
            src_rgb: 1,
            dst_rgb: 17,
            op_rgb: 0,
            src_a: 1,
            dst_a: 17,
            op_a: 0,
        }
    }
}

fn draw(c: Color, fmt: u32, software: bool) -> DrawTarget {
    if c.pixel_format == 0 {
        return DrawTarget::default();
    }
    let mask = c.write_mask;
    let write_mask = if fmt == BGR10_XR {
        u8::from(mask & 14 != 0)
    } else {
        ((mask >> 3) & 1) | ((mask >> 1) & 2) | ((mask << 1) & 4) | ((mask << 3) & 8)
    };
    let f = c.factors;
    DrawTarget {
        blend: c.blend != 0 && !software,
        write_mask,
        factors: Blend {
            src_rgb: target(fmt, f.src_rgb),
            dst_rgb: target(fmt, f.dst_rgb),
            op_rgb: f.op_rgb,
            src_a: target(fmt, f.src_a),
            dst_a: target(fmt, f.dst_a),
            op_a: f.op_a,
        },
    }
}

fn check(c: Color, fmt: u32, flags: u8) {
    let msaa = flags & 1 != 0;
    let alpha = flags & 2 != 0;
    let blendable = flags & 4 != 0;
    let software = flags & 8 != 0;
    let index = if flags & 16 != 0 { 7 } else { 0 };
    let f = c.factors;
    let no_alpha =
        matches!(fmt, R16F | RG16F) && (matches!(f.src_rgb, 4 | 5) || matches!(f.dst_rgb, 4 | 5));
    let factors = [f.src_rgb, f.dst_rgb, f.src_a, f.dst_a];
    let mode = if fmt == BGR10_XR && (index != 0 || msaa || c.blend != 0 || alpha) {
        BlendMode::InvalidXr
    } else if c.blend != 0 && (factors.iter().any(|&v| v > 18) || f.op_rgb > 4 || f.op_a > 4) {
        BlendMode::InvalidBlend
    } else if c.blend != 0 && (!blendable || no_alpha || factors.iter().any(|&v| v > 14)) {
        BlendMode::Software
    } else {
        BlendMode::Hardware
    };
    assert_eq!(c.mode(fmt, index, msaa, alpha, blendable), mode);
    assert_eq!(c.shader(), shader(c));
    assert_eq!(c.target(fmt, software), draw(c, fmt, software));
}

pub(super) fn pipeline() {
    for count in [0, 1, 2, 3, 4, 8, u32::MAX] {
        for flags in 0..4 {
            let s = samples(count, flags & 1 != 0, flags & 2 != 0);
            assert_eq!(
                s.count,
                if count <= 1 {
                    1
                } else if count == 4 {
                    4
                } else {
                    0
                }
            );
            assert_eq!(s.msaa, count == 4);
            assert_eq!(s.coverage, s.msaa && flags & 1 != 0);
            assert_eq!(s.mask, s.msaa && flags & 2 != 0);
        }
    }
    let mut c = [Color::default(); 8];
    c[0].pixel_format = 80;
    c[0].write_mask = 15;
    c[7].pixel_format = 70;
    c[7].blend = 1;
    c[7].factors.src_a = 16;
    c[7].write_mask = 3;
    let blendable = |fmt| {
        assert_eq!(fmt, RGBA8_UNORM);
        true
    };
    let plan = color_plan(&c, true, false, false, blendable);
    assert_eq!(plan.error, ColorError::None);
    assert!(plan.count == 8 && plan.software);
    assert_eq!(
        (plan.formats[0], plan.formats[7]),
        (BGRA8_UNORM, RGBA8_UNORM)
    );
    assert_eq!(plan.colors, c);
    assert_eq!(plan.blends, c.map(shader));
    let plan = color_plan(&c, false, true, true, blendable);
    assert_eq!(plan.error, ColorError::None);
    assert!(plan.count == 8 && !plan.software);
    assert_eq!(
        (
            plan.colors[7].blend,
            plan.colors[7].write_mask,
            plan.colors[0].write_mask
        ),
        (0, 0, 0)
    );
    c[7].factors.src_a = 19;
    let plan = color_plan(&c, false, false, false, blendable);
    assert_eq!((plan.error, plan.failed), (ColorError::Blend, 7));
    c[4].pixel_format = 554;
    let plan = color_plan(&c, true, false, false, blendable);
    assert_eq!((plan.error, plan.failed), (ColorError::Xr, 4));
    c[2].pixel_format = u32::MAX;
    let plan = color_plan(&c, true, false, false, blendable);
    assert_eq!((plan.error, plan.failed), (ColorError::Format, 2));
}

pub(super) fn blend() {
    for fmt in 0..=ASTC_12X12_SRGB {
        for f in 0..=255 {
            assert_eq!(target_factor(fmt, f), target(fmt, f));
            let mut color = Color {
                pixel_format: 70,
                write_mask: f,
                blend: 1,
                factors: Blend {
                    src_rgb: 1,
                    dst_rgb: 2,
                    src_a: 3,
                    dst_a: 4,
                    ..Default::default()
                },
            };
            for field in 0..6 {
                let mut c = color;
                let b = &mut c.factors;
                let fields = [
                    &mut b.src_rgb,
                    &mut b.dst_rgb,
                    &mut b.src_a,
                    &mut b.dst_a,
                    &mut b.op_rgb,
                    &mut b.op_a,
                ];
                *fields[field] = f;
                check(c, fmt, 4);
                check(c, fmt, 8);
            }
            color.blend = 0;
            check(color, fmt, 0);
        }
    }
    for flags in 0..128 {
        let c = Color {
            pixel_format: if flags & 32 != 0 { 554 } else { 0 },
            blend: flags & 64,
            write_mask: 14,
            factors: Blend {
                src_rgb: 9,
                dst_rgb: 10,
                src_a: 16,
                dst_a: 18,
                ..Default::default()
            },
        };
        check(c, BGR10_XR, flags);
    }
}
