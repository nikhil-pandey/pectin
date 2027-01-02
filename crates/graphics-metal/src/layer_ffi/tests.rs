//! Compositor bindings and layer placement from tests/graphics/test_layers.c at 0b0f89f6.
use super::{Arguments, Bytes, Layer, Source, layer};
use crate::bitmap::{Bitmap, Coverage};
use crate::texture::choice::{Choice, candidate};
use crate::texture_choice_ffi::sample_texture;
use core::ffi::CStr;
use core::ptr::{null, null_mut};

fn binding(bytes: &[u8]) -> Bytes {
    Bytes {
        base: bytes.as_ptr(),
        bytes: bytes.len(),
    }
}

fn rectangle(x: usize, y: usize, width: usize, height: usize) -> Layer {
    Layer {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn attributes() {
    let color = [1.0_f32, 0.0, 0.0, 1.0, 0.5, 0.25, 0.75, 1.01];
    let mut bytes = [0_u8; 129];
    bytes[1..33].copy_from_slice(color.map(f32::to_ne_bytes).as_flattened());
    let mut values = binding(&bytes[1..33]);
    // SAFETY: Both lengths are bounded by the initialized bytes starting at offset one.
    let read_color = |data: Bytes| layer::color(|offset| unsafe { data.read(offset) });
    assert_eq!(read_color(values), Some(0xff7f3fbf));
    values.bytes -= 1;
    assert_eq!(read_color(values), None);
    let mut args = Arguments::default();
    args.bind(2, values, true);
    args.bind(14, binding(&bytes[..15]), false);
    assert_eq!(args.first.base, bytes[1..].as_ptr());
    assert_eq!(args.mask, 0x44000);
    // SAFETY: Each binding still refers to the initialized array above.
    let origin = |data: Bytes| unsafe { data.read(0) }.and_then(layer::origin);
    let point = origin(args.first).unwrap();
    assert_eq!([point.x, point.y], [1.0, 0.0]);
    assert!(origin(args.slots[14]).is_none());
}

fn quad(vertices: &[u8], width: usize, height: usize) -> Option<Layer> {
    let input = binding(vertices);
    layer::quad(input.bytes, width, height, |offset| {
        // SAFETY: The slice covers every complete stride through return.
        unsafe { input.read(offset) }
    })
}

#[test]
fn pixel_and_normalized_quads() {
    for stride in [8, 16, 24, 32] {
        let mut bytes = [0_u8; 129];
        for i in 0..4 {
            let point = [
                if i % 2 == 1 { 80.0_f32 } else { 6.0 },
                if i / 2 == 1 { 40.0 } else { 14.0 },
            ];
            let start = 1 + i * stride;
            bytes[start..start + 8].copy_from_slice(point.map(f32::to_ne_bytes).as_flattened());
        }
        let vertices = &bytes[1..][..stride * 4];
        assert_eq!(quad(vertices, 128, 128), Some(rectangle(6, 14, 74, 26)));
    }
    let ndc = [-1.0_f32, 0.0, 0.0, 0.0, -1.0, 1.0, 0.0, 1.0];
    assert_eq!(
        quad(ndc.map(f32::to_ne_bytes).as_flattened(), 640, 480),
        Some(rectangle(0, 0, 320, 240))
    );
    let unit = [0.0_f32, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    assert!(quad(unit.map(f32::to_ne_bytes).as_flattened(), 640, 480).is_none());
}

#[test]
fn placement() {
    let view = rectangle(4, 5, 800, 600);
    let mut src = Source {
        width: 128,
        height: 128,
        format: 80,
        x: 82,
        y: 13,
        positioned: true,
        offscreen: false,
        constrained: false,
    };
    assert_eq!(src.place(1920, 1080, view), rectangle(82, 939, 128, 128));
    src.height = 24;
    src.format = 1;
    assert_eq!(src.place(1920, 1080, view), rectangle(82, 13, 128, 24));
    src.width = 64;
    src.height = 64;
    src.offscreen = true;
    assert_eq!(src.place(448, 256, view), rectangle(82, 179, 64, 64));
    src.positioned = false;
    let centered = src.place(448, 256, view);
    assert_eq!([centered.x, centered.y], [192, 96]);
    src.constrained = true;
    let clipped = src.place(448, 256, view);
    assert_eq!([clipped.x, clipped.y], [4, 5]);
}

#[test]
fn sample_bounds_and_icon_probe() {
    let mut bytes = [0_u8; 1024];
    let count = |bytes: &mut [u8], width| {
        let bitmap = Bitmap {
            base: bytes.as_mut_ptr(),
            pitch: 1024,
            length: bytes.len(),
            width,
            height: 1,
            format: 1,
        };
        let none = Coverage {
            base: null(),
            pitch: 0,
            length: 0,
        };
        // SAFETY: The slice covers the declared length, with no alpha plane.
        unsafe { sample_texture(bitmap, none) }
    };
    bytes[960] = 100;
    assert_eq!(count(&mut bytes, 1024), 1);
    bytes[42] = 255;
    assert_eq!(count(&mut bytes, 1024), 2);
    assert_eq!(count(&mut bytes, 1023), 1);
    assert_eq!(count(&mut bytes[..1023], 1023), 0);
}

#[test]
fn texture_selection() {
    for kind in 0..4 {
        assert_eq!(candidate(kind, 32, 32, 80, false), kind >= 2);
        assert!(candidate(kind, 32, 32, 80, true));
        assert!(candidate(kind, 32, 32, 81, false));
        assert!(!candidate(kind, 1, 32, 80, true));
    }
    const PRIMARY: u32 = 0;
    const FRAGMENT: u32 = 1;
    let empty = || Choice {
        chosen: null_mut(),
        empty: null_mut(),
        samples: 0,
        score: 0,
        label: null(),
    };
    let mut tokens = [0_i32; 3];
    let [a, b, d] = tokens.each_mut().map(|t| core::ptr::from_mut(t).cast());
    let mut best = empty();
    assert!(!best.consider(PRIMARY, a, 0, 0, false));
    assert!(!best.consider(FRAGMENT, b, 0, 0, false));
    assert_eq!(best.empty, a);
    assert!(best.chosen.is_null());
    assert!(!best.consider(FRAGMENT, a, 10, 4096, false));
    assert!(!best.consider(FRAGMENT, b, 1, 1024, true));
    assert!(!best.consider(FRAGMENT, d, 9, 1024, true));
    assert_eq!(best.chosen, b);
    assert_eq!(best.samples, 1);
    assert!(!best.label.is_null());
    // SAFETY: consider assigns only static C strings to a winning binding.
    assert_eq!(unsafe { CStr::from_ptr(best.label) }, c"ftex");
    assert!(!best.consider(FRAGMENT, d, 4, 2048, true));
    assert_eq!(best.chosen, d);
    best = empty();
    assert!(best.consider(PRIMARY, d, 3, 10, false));
    assert!(!best.label.is_null());
    // SAFETY: The primary choice likewise supplies a static label.
    assert_eq!(unsafe { CStr::from_ptr(best.label) }, c"ftex3");
}
