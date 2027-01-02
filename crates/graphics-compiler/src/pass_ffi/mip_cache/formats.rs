//! Packed channel order and the Metal, TMU and block sizes of compressed images.
#![forbid(unsafe_code)]

use super::{Fixture, Pass, Texture};
use crate::texture::format::{Format, UNSUPPORTED, lookup, target};
use pectin_graphics_layout::image::{Miptree, block, cpp, format::*};

fn sampled(desc: &Format) -> u32 {
    assert_ne!(desc.tmu, UNSUPPORTED);
    assert_eq!(desc.wide, 0);
    u32::from(desc.tmu)
}

pub(super) fn packed() {
    for metal in [90, 94] {
        let render = u32::from(target(metal).unwrap());
        assert_eq!(cpp(render), 4);
        assert_eq!(render == RGB10A2_UNORM, metal == 90);
        let desc = lookup(metal).unwrap();
        assert_eq!(desc.bytes(), 4);
        assert!(desc.has_alpha() && desc.inexact != 0);
        assert_eq!(sampled(desc), render);
    }
}

impl Fixture<'_> {
    pub(super) fn astc_mips(&self, (handle, va): (u32, u32)) {
        let mut texture = Texture {
            handle,
            va,
            width: 129,
            height: 65,
            pitch: 320,
            pixel_format: 194,
            levels: 4,
            ..Texture::default()
        };
        texture.level_offset[..4].copy_from_slice(&[0, 2880, 3392, 3520]);
        texture.level_pitch[..4].copy_from_slice(&[320, 128, 64, 64]);
        assert_eq!(texture.source_span(), 3584);
        let format = sampled(lookup(texture.pixel_format).unwrap());
        assert_eq!(format, ASTC_4X4_SRGB + 7);
        assert_eq!(cpp(format), 16);
        let pass = Pass::new();
        let mut error = [0; 128];
        let surface = self.shadow(&pass, &texture, format, &mut error);
        assert_eq!((surface.width, surface.height), (129, 65));
        let start = self.device.tfu_count();
        pass.copy(&mut error);
        assert_eq!(self.device.tfu_count(), start + 4);
        let blocks = [(9 << 16) | 17, (4 << 16) | 8, (2 << 16) | 4, (1 << 16) | 2];
        for (level, dimensions) in blocks.into_iter().enumerate() {
            assert_eq!(
                self.device.tfu(start + level as u32),
                (
                    va + texture.level_offset[level],
                    dimensions,
                    texture.level_pitch[level] / 16,
                )
            );
        }
        self.release(pass);
    }
}

fn span(pixel_format: u32) -> u32 {
    Texture {
        width: 129,
        height: 65,
        pitch: 1024,
        pixel_format,
        ..Texture::default()
    }
    .source_span()
}

pub(super) fn astc_sizes() {
    const SIZES: [(u32, u32, u8, u8); 14] = [
        (204, 64, 4, 4),
        (205, 65, 5, 4),
        (206, 66, 5, 5),
        (207, 67, 6, 5),
        (208, 68, 6, 6),
        (210, 69, 8, 5),
        (211, 70, 8, 6),
        (212, 71, 8, 8),
        (213, 72, 10, 5),
        (214, 73, 10, 6),
        (215, 74, 10, 8),
        (216, 75, 10, 10),
        (217, 76, 12, 10),
        (218, 77, 12, 12),
    ];
    for srgb in [false, true] {
        for (metal, kind, width, height) in SIZES {
            let desc = lookup(metal - if srgb { 18 } else { 0 }).unwrap();
            assert_eq!(desc.srgb != 0, srgb);
            assert_eq!(desc.bytes(), 16);
            let format = sampled(desc);
            assert_eq!(format >= ASTC_4X4_SRGB, srgb);
            assert_eq!(cpp(format), 16);
            assert_eq!(64 + (format - ASTC_4X4) % 14, kind);
            let b = block(format);
            assert_eq!((b.width, b.height), (width, height));
            assert!(Miptree::layout(129, 65, format, 8).is_some());
            assert_eq!(span(desc.metal), 1024 * 65u32.div_ceil(u32::from(b.height)));
        }
    }
    for unsupported in [191, 209, 222] {
        assert!(lookup(unsupported).is_none());
    }
}

pub(super) fn etc_sizes() {
    for (metal, bytes, srgb) in [
        (170, 8, false),
        (172, 8, false),
        (174, 16, false),
        (176, 16, false),
        (178, 16, false),
        (179, 16, true),
        (180, 8, false),
        (181, 8, true),
        (182, 8, false),
        (183, 8, true),
    ] {
        let desc = lookup(metal).unwrap();
        assert_eq!(desc.srgb != 0, srgb);
        assert_eq!(desc.bytes(), bytes);
        let format = sampled(desc);
        assert_eq!(cpp(format), bytes);
        let b = block(format);
        assert_eq!((b.width, b.height), (4, 4));
        assert_eq!(span(desc.metal), 1024 * 17);
    }
}
