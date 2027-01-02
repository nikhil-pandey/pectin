// Port of tests/graphics/test_transfer.c at 3ed2fff8.
use super::{Level, Region, Strides, Transfer, block_range};
use crate::pixels::Format;

#[test]
fn compressed_edges() {
    assert!(!block_range(1, 16, 17, 8));
    assert!(!block_range(8, 7, 17, 8));
    assert!(!block_range(8, 10, 17, 8));
    const COMPRESSED: Level = Level {
        capacity: 192,
        offset: 0,
        pitch: 64,
        pixel_bytes: 16,
        width: 17,
        height: 19,
        planes: 1,
    };
    let edge = Region {
        x: 8,
        y: 16,
        z: 0,
        width: 9,
        height: 3,
        depth: 1,
    };
    let (level, blocks) = edge
        .into_blocks(COMPRESSED, Format::new(194).block)
        .unwrap();
    let plan = blocks
        .transfer(level, Strides { row: 32, plane: 0 })
        .unwrap();
    assert_eq!((plan.offset, plan.rows, plan.bytes), (144, 1, 32));

    // The last 6 × 5 block of a 13 × 11 image is cut off on both axes.
    let compressed = Level {
        width: 13,
        height: 11,
        ..COMPRESSED
    };
    let edge = Region {
        x: 6,
        y: 5,
        width: 7,
        height: 6,
        ..edge
    };
    let format = Format::new(207);
    assert_eq!(format.bytes, 16);
    let (level, blocks) = edge.into_blocks(compressed, format.block).unwrap();
    assert_eq!((level.width, level.height), (3, 3));
    assert_eq!(
        (blocks.x, blocks.y, blocks.width, blocks.height),
        (1, 1, 2, 2)
    );
    for format in [191, 209, 222] {
        assert_eq!(Format::new(format).block.width, 1);
    }
    assert_eq!(Format::new(250).bytes, 2);
}

const LEVEL: Level = Level {
    capacity: 199,
    offset: 9,
    pitch: 16,
    pixel_bytes: 2,
    width: 7,
    height: 4,
    planes: 3,
};
const PACKED: Strides = Strides { row: 0, plane: 0 };

fn copy(plan: &Transfer, upload: bool, destination: &mut [u8], source: &[u8]) {
    plan.copy_rows(upload, |dst, src, bytes| {
        destination[dst..dst + bytes].copy_from_slice(&source[src..src + bytes]);
    });
}

fn check_box(input: &[u8; 199], region: Region, pad: usize) {
    let Region {
        x,
        y,
        z,
        width,
        height,
        depth,
    } = region;
    let row = 2 * width + pad;
    let plane = row * height + pad;
    let strides = if pad == 0 {
        PACKED
    } else {
        Strides { row, plane }
    };
    let plan = region.transfer(LEVEL, strides).unwrap();

    // Compute each byte from its host or texture position independently of
    // the plan, including padding and the bytes before the start of the view.
    let mut host = [0; 256];
    copy(&plan, false, &mut host, input);
    for (i, &value) in host.iter().enumerate() {
        let image = i / plane;
        let line = i % plane / row;
        let column = i % plane % row;
        let expected = if image < depth && line < height && column < 2 * width {
            input[9 + (z + image) * 64 + (y + line) * 16 + 2 * x + column]
        } else {
            0
        };
        assert_eq!(value, expected, "host byte {i}");
    }
    let mut output = [0; 199];
    copy(&plan, true, &mut output, &host);
    for (i, &value) in output.iter().enumerate() {
        let offset = i.wrapping_sub(9);
        let inside = (z..z + depth).contains(&(offset / 64))
            && (y..y + height).contains(&(offset % 64 / 16))
            && (2 * x..2 * (x + width)).contains(&(offset % 16));
        assert_eq!(value, if inside { input[i] } else { 0 }, "texture byte {i}");
    }
}

#[test]
fn all_nonempty_boxes() {
    let input = core::array::from_fn(|i| (i + 1) as u8);
    let mut cases = 0;
    for z in 0..3 {
        for y in 0..4 {
            for x in 0..7 {
                for depth in 1..=3 - z {
                    for height in 1..=4 - y {
                        for width in 1..=7 - x {
                            let region = Region {
                                x,
                                y,
                                z,
                                width,
                                height,
                                depth,
                            };
                            for pad in [0, 2] {
                                check_box(&input, region, pad);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 3360);
}

#[test]
fn bounds_strides_and_contiguous_rows() {
    let all = Region {
        x: 0,
        y: 0,
        z: 0,
        width: 7,
        height: 4,
        depth: 3,
    };
    for level in [
        Level {
            capacity: 198,
            ..LEVEL
        },
        Level {
            offset: usize::MAX - 100,
            ..LEVEL
        },
        Level {
            pitch: usize::MAX,
            ..LEVEL
        },
    ] {
        assert!(all.transfer(level, PACKED).is_none());
    }
    let overflow = Region {
        z: 1,
        depth: usize::MAX,
        ..all
    };
    assert!(overflow.transfer(LEVEL, PACKED).is_none());
    for (row, plane) in [(usize::MAX, 0), (14, usize::MAX), (14, 55), (13, 0)] {
        assert!(all.transfer(LEVEL, Strides { row, plane }).is_none());
    }
    let contiguous = Level { pitch: 14, ..LEVEL };
    let plan = all.transfer(contiguous, PACKED).unwrap();
    let input: [u8; 199] = core::array::from_fn(|i| (i + 1) as u8);
    let mut host = [0; 256];
    copy(&plan, false, &mut host, &input);
    assert_eq!(host[..168], input[9..9 + 168]);
}
