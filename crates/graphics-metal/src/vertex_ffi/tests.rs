//! Vertex records from tests/graphics/test_geometry.c at 3ed2fff8.
use super::{Buffer, Geometry, Pulled, Request, prepare_inputs};
use crate::draw::Vertex;

fn geometry(config: Option<&[u8]>, packed: bool) -> Geometry {
    let request = Request {
        shader: Vertex::QuartzGeneric as i32,
        count: 1,
        index_bytes: 0,
        index_type: 0,
        indexed: false,
        packed,
    };
    let config = Buffer {
        base: config.map_or(core::ptr::null(), <[u8]>::as_ptr),
        length: config.map_or(4, <[u8]>::len),
    };
    // SAFETY: Both pipeline arrays and the optional configuration are initialized.
    unsafe { prepare_inputs(request, &[0; 8], &[0; 8], config) }.geometry
}

fn vertex(layout: &Geometry, bytes: &[u8], index: usize) -> Pulled {
    let buffer = Buffer {
        base: bytes.as_ptr(),
        length: bytes.len(),
    };
    // SAFETY: The complete slice is initialized, including unaligned fields.
    unsafe { buffer.pull(layout, index) }
}

fn diameter(layout: &Geometry, bytes: &[u8]) -> f32 {
    let buffer = Buffer {
        base: bytes.as_ptr(),
        length: bytes.len(),
    };
    // SAFETY: The complete slice is initialized and remains live through the read.
    unsafe { buffer.diameter(layout, 0) }
}

fn lines(packed: bool) {
    const COUNT: usize = 182;
    let layout = geometry(Some(&[0, 0, 1, 0]), packed);
    let stride = if packed { 12 } else { 16 };
    let mut storage = [0_u8; 1 + COUNT * 16];
    let bytes = &mut storage[1..1 + COUNT * stride];
    for (i, line) in bytes.chunks_exact_mut(stride).enumerate() {
        line[..4].copy_from_slice(&(i as f32).to_ne_bytes());
        line[4..8].copy_from_slice(&((i / 2) as f32).to_ne_bytes());
        if packed {
            line[8..].copy_from_slice(&[0, 255, 0, 255]);
        } else {
            // Binary16 encodings of 1.5, -0.5, 0 and 1.
            line[8..].copy_from_slice(
                [0x3e00_u16, 0xb800, 0, 0x3c00]
                    .map(u16::to_ne_bytes)
                    .as_flattened(),
            );
        }
    }
    for i in 0..COUNT {
        let value = vertex(&layout, bytes, i);
        assert!(value.valid);
        assert_eq!(value.position, [i as f32, (i / 2) as f32, 0., 1.]);
        assert_eq!(value.texture0, [0.; 2]);
        assert_eq!(value.texture1, [0.; 2]);
        assert_eq!(
            value.color,
            if packed {
                [0., 1., 0., 1.]
            } else {
                [1.5, -0.5, 0., 1.]
            }
        );
    }
    assert!(!vertex(&layout, bytes, COUNT).valid);
    assert!(!vertex(&layout, &bytes[..bytes.len() - 1], COUNT - 1).valid);
    assert!(layout.fields(bytes.len(), usize::MAX).is_none());
}

#[test]
fn surface_line_and_point_records() {
    lines(true);
    lines(false);
    let mut config = [1, 0, 2, 0];
    let mut bytes = [0_u8; 48];
    bytes[..12].copy_from_slice([1., 2., 3.].map(f32::to_ne_bytes).as_flattened());
    bytes[12..16].copy_from_slice(&[255, 0, 1, 255]);
    let layout = geometry(Some(&config), false);
    let point = vertex(&layout, &bytes[..16], 0);
    assert!(point.valid);
    assert_eq!(point.position, [1., 2., 0., 1.]);
    assert_eq!(diameter(&layout, &bytes[..16]), 3.);
    assert_eq!(point.color[0], 1.);
    assert_eq!(point.color[3], 1.);
    assert_eq!(diameter(&layout, &bytes[..15]), 0.);

    config[2] = 0;
    bytes[..32].copy_from_slice(
        [1., 2., 3., 4., 5., 6., 7., 8.]
            .map(f32::to_ne_bytes)
            .as_flattened(),
    );
    bytes[32..40].copy_from_slice(
        [0xbc00_u16, 0, 0x4000, 0x3c00]
            .map(u16::to_ne_bytes)
            .as_flattened(),
    );
    let surface = vertex(&geometry(Some(&config), false), &bytes, 0);
    assert!(surface.valid);
    assert_eq!(surface.position[2..], [3., 4.]);
    assert_eq!(surface.texture0[0], 5.);
    assert_eq!(surface.texture1[1], 8.);
    assert_eq!(surface.color[0], -1.);
    assert_eq!(surface.color[2], 2.);
    bytes[32..36].copy_from_slice(&[0, 255, 0, 255]);
    let surface = vertex(&geometry(Some(&config), true), &bytes, 0);
    assert!(surface.valid);
    assert_eq!(surface.color, [0., 1., 0., 1.]);

    config[2] = 3;
    assert_eq!(geometry(Some(&config), false).stride, 0);
    assert_eq!(geometry(Some(&config[..2]), false).stride, 0);
    assert_eq!(geometry(None, false).stride, 0);
}
