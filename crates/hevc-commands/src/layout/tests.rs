//! Stripe and row transitions from tests/hevc/layout.c. The C workload also
//! checks the nullable output and compares all eleven words through the ABI.

use super::{MAX_SIDE, Status, sizes};

fn check(width: u32, height: u32, depth: u32) {
    let result = sizes(width, height, depth);
    if width * height > 8_912_896 {
        assert!(matches!(result, Err(Status::Size)));
        return;
    }
    let Ok(z) = result else {
        panic!("rejected {width}x{height} at depth {depth}");
    };
    let stripe = if depth == 8 { 128 } else { 96 };
    assert!(z.columns * stripe >= width && (z.columns - 1) * stripe < width);
    let lines = z.chroma_offset / 128;
    assert!(lines.is_multiple_of(16) && lines >= height && lines < height + 16);
    assert_eq!(z.chroma_offset, lines * 128);
    assert_eq!(z.column_height * 2, lines * 3);
    assert_eq!(z.luma_pitch, z.column_height * 128);
    assert_eq!(z.output, z.columns * z.luma_pitch);
    assert!(z.motion_pitch.is_multiple_of(64) && z.motion_pitch >= z.columns * stripe);
    assert!(z.motion_pitch < z.columns * stripe + 64);
    assert_eq!(z.motion, z.motion_pitch * 4 * height.div_ceil(64));
    assert_eq!(z.fifo, 65536);
    let samples = z.columns * stripe * lines;
    assert!(z.prediction.is_multiple_of(16384) && z.prediction * 8 >= samples * 3);
    assert!(z.coefficients.is_multiple_of(16384) && z.coefficients * 2 >= samples * 3);
    assert!(z.bitstream.is_multiple_of(16384) && z.bitstream <= 16 * 1024 * 1024);
    assert!(z.bitstream * 64 >= samples * if depth == 8 { 36 } else { 45 });
    if samples <= 1 << 20 {
        assert!(z.bitstream * 2 >= samples * 3);
    }
    if height > 16 {
        let Ok(previous) = sizes(width, height - 1, depth) else {
            panic!("rejected preceding row of {width}x{height} at depth {depth}");
        };
        assert!(z.bitstream >= previous.bitstream);
        assert!(z.prediction >= previous.prediction && z.coefficients >= previous.coefficients);
    }
}

#[test]
fn sand_stripes_and_rows() {
    assert!(matches!(sizes(16, 16, 9), Err(Status::BitDepth)));
    assert!(matches!(sizes(15, 16, 8), Err(Status::Size)));
    assert!(matches!(sizes(16, 0, 10), Err(Status::Size)));
    assert!(matches!(sizes(u32::MAX, u32::MAX, 8), Err(Status::Size)));
    assert!(matches!(sizes(16, 4097, 10), Err(Status::Size)));
    for depth in [8, 10] {
        for width in 16..=MAX_SIDE {
            for height in (16..=MAX_SIDE).step_by(16) {
                check(width, height, depth);
                if height < MAX_SIDE {
                    check(width, height + 1, depth);
                }
            }
        }
    }
}
