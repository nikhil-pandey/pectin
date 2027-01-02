//! Render-pass comparisons with mfcs.c, using deterministic V3D geometry.
mod attachments;
mod params;
mod submission;

use super::{BindingStatus, Diagnostic, Formats, Texture};
use core::ffi::CStr;
use pectin_graphics_layout::image::format::*;

const SIZES: [u32; 14] = [
    0,
    1,
    2,
    4,
    15,
    16,
    47,
    65,
    256,
    257,
    512,
    65535,
    65536,
    u32::MAX,
];

pub(super) struct Geometry;

impl Formats for Geometry {
    fn cpp(&self, format: u32) -> u32 {
        match format {
            S8 | R8_UNORM => 1,
            D16 => 2,
            RGBA16F => 8,
            _ => 4,
        }
    }

    fn resolvable(&self, format: u32) -> bool {
        !matches!(format, R32F | BGR10_XR)
    }

    fn uif_size(&self, width: u32, height: u32, format: u32) -> u32 {
        let pitch = width.wrapping_mul(self.cpp(format)).wrapping_add(63) & !63;
        pitch.wrapping_mul(height.wrapping_add(15) & !15)
    }
}

pub(super) fn check(diagnostic: Diagnostic, message: &str) {
    assert_eq!(
        CStr::from_bytes_until_nul(&diagnostic.text)
            .unwrap()
            .to_bytes(),
        message.as_bytes()
    );
}

fn binding_diagnostics() {
    use BindingStatus::*;
    check(
        UnboundSampler.diagnostic(15, 0, 0, false, || panic!("unbound sampler read")),
        "sampler 15 is not bound",
    );
    check(
        UnboundTexture.diagnostic(0, 0, 0, false, || panic!("unbound texture read")),
        "texture 0 is not bound or has no GPU memory",
    );
    let mut t = Texture {
        kind: 7,
        swizzle: 0x7abc,
        pixel_format: u32::MAX,
        offset: 12,
        pitch: 64,
        ..Texture::default()
    };
    t.level_offset[14] = 42;
    t.level_pitch[14] = 27;
    for (status, render, message) in [
        (
            Unsupported,
            true,
            "texture 2 pixel format 4294967295 is not supported",
        ),
        (
            CompressedWrite,
            false,
            "texture 2 (compressed) cannot be written",
        ),
        (
            SubsampledWrite,
            false,
            "texture 2 pixel format 4294967295 (4:2:x) cannot be written",
        ),
        (Misaligned, true, "texture 2 is misaligned"),
        (
            Misaligned,
            false,
            "texture 2 is misaligned (offset 12, pitch 64)",
        ),
        (
            MisalignedMip,
            false,
            "texture 2 mip 14 is misaligned (offset 42, pitch 27)",
        ),
        (
            WrongKind,
            true,
            "texture 2 is a cube array texture, the function takes a 2D multisample texture",
        ),
        (
            WrongKind,
            false,
            "texture 2 is a cube array texture, the kernel takes a 2D multisample texture",
        ),
        (
            InvalidSwizzle,
            true,
            "texture 2 swizzle 00007abc is not a MTLTextureSwizzleChannels",
        ),
    ] {
        check(status.diagnostic(2, 6, 14, render, || &t), message);
    }
    t.kind = u8::MAX;
    check(
        WrongKind.diagnostic(1, 0, 0, false, || &t),
        "texture 1 is a unknown texture, the kernel takes a 2D texture",
    );
}

#[test]
fn pass() {
    use crate::resources::parity as resources;
    binding_diagnostics();
    super::creation::parity::creation();
    params::packing();
    submission::split();
    submission::store_actions();
    submission::submission();
    submission::completion();
    resources::bindings();
    resources::retire();
    resources::waits();
    resources::copies_and_inputs();
    crate::pass_ffi::parity::counters();
    attachments::plans();
    attachments::images();
    params::planes();
}
