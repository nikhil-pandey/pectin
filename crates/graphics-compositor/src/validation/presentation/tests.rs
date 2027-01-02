//! Clear, quad and display cases from tests/graphics/validation_parity.c at 3764e180.
use super::{Color, Quad, quad};
use crate::validation::tests::surface;

impl Quad {
    pub(crate) fn bytes(&self) -> [[u32; 10]; 6] {
        self.0.map(|vertex| vertex.map(f32::to_bits))
    }
}

fn check_vertices(quad: Quad, corners: [[f32; 2]; 4], rgba: [f32; 4]) {
    for (vertex, index) in quad.0.into_iter().zip([0, 1, 2, 1, 3, 2]) {
        let [x, y] = corners[index];
        let [r, g, b, a] = rgba;
        let expected = [x, y, 0.0, 0.0, 0.0, 0.0, r, g, b, a];
        assert_eq!(vertex.map(f32::to_bits), expected.map(f32::to_bits));
    }
}

#[test]
fn clears_and_scanout_pairs() {
    check_vertices(
        quad(0, 0, Color([0.0; 4]), true),
        [[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]],
        [0.0; 4],
    );
    let colors = [
        ([0.0; 4], [0.0; 4]),
        ([-1.0, -0.0, 0.0, -2.0], [0.0, -0.0, 0.0, 0.0]),
        ([1.0, 2.0, -1.0, 0.5], [1.0, 1.0, 0.0, 0.5]),
        (
            [f32::NAN, f32::NEG_INFINITY, f32::INFINITY, 0.0],
            [f32::NAN, 0.0, 1.0, 0.0],
        ),
    ];
    for fmt in -1..=17 {
        for bits in 0..512 {
            let mut dst = surface(fmt);
            if bits & 1 != 0 {
                dst.handle = 0;
            }
            if bits & 2 != 0 {
                dst.va = 0;
            }
            if bits & 4 != 0 {
                dst.offset = 1;
            }
            if bits & 8 != 0 {
                dst.pitch = 31;
            }
            if bits & 16 != 0 {
                dst.bpp = 1;
            }
            if bits & 32 != 0 {
                dst.width = 8193;
            }
            if bits & 64 != 0 {
                dst.height = 8193;
            }
            if bits & 128 != 0 {
                dst.len = u32::MAX;
            }
            if bits & 256 != 0 {
                dst.offset = u32::MAX - 3;
            }
            for (index, (input, expected)) in colors.into_iter().enumerate() {
                // Only enlarging the allocation leaves every hardware bound
                // valid. The first two colors both clamp to transparent black.
                let action = match (fmt, index, bits) {
                    (16, 2 | 3, _) => 0,
                    (5, 0 | 1, 0 | 128) | (0 | 1 | 11 | 16, _, 0 | 128) => 2,
                    _ => 1,
                };
                let plan = dst.clear(Color(input));
                assert_eq!(plan.action, action);
                assert_eq!(plan.color.0.map(f32::to_bits), expected.map(f32::to_bits));
                if action == 1 {
                    let w = dst.width as f32;
                    let h = dst.height as f32;
                    check_vertices(
                        quad(dst.width, dst.height, plan.color, false),
                        [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]],
                        expected,
                    );
                }
            }
            for source_fmt in 0..=5 {
                let mut src = surface(source_fmt);
                src.handle = (bits >> 1) % 3;
                let same_shape = bits & (32 | 64) == 0;
                let display = fmt == 0 && bits & 1 == 0 && src.handle != 1 && same_shape;
                // Pairing needs storage and four-byte pixels. Tile copies need
                // two distinct GPU handles and a nonempty list of at most 96.
                let pair = display && matches!(source_fmt, 0 | 5) && bits & (16 | 256) == 0;
                assert_eq!(src.can_pair(&dst), pair);
                for count in [-1, 0, 1, 96, 97] {
                    let copy =
                        display && source_fmt == 0 && src.handle == 2 && matches!(count, 1 | 96);
                    assert_eq!(src.can_copy_tiles(&dst, count), copy);
                }
            }
        }
    }
}
