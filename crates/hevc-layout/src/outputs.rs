//! Preserve the caller storage checks from the original command comparison.
use super::{Sizes, Status, sizes};

const SENTINEL: u32 = 0xa5a5_a5a5;
const UNTOUCHED: [u32; 11] = [SENTINEL; 11];

fn write_sizes(width: u32, height: u32, depth: u32, output: Option<&mut Sizes>) -> Status {
    let Some(output) = output else {
        return Status::Argument;
    };
    match sizes(width, height, depth) {
        Ok(result) => {
            *output = result;
            Status::Ok
        }
        Err(status) => status,
    }
}

fn check(width: u32, height: u32, depth: u32) -> bool {
    let mut sizes = Sizes {
        columns: SENTINEL,
        column_height: SENTINEL,
        luma_pitch: SENTINEL,
        chroma_offset: SENTINEL,
        output: SENTINEL,
        motion_pitch: SENTINEL,
        motion: SENTINEL,
        prediction: SENTINEL,
        coefficients: SENTINEL,
        fifo: SENTINEL,
        bitstream: SENTINEL,
    };
    let status = write_sizes(width, height, depth, Some(&mut sizes));
    let actual = [
        sizes.columns,
        sizes.column_height,
        sizes.luma_pitch,
        sizes.chroma_offset,
        sizes.output,
        sizes.motion_pitch,
        sizes.motion,
        sizes.prediction,
        sizes.coefficients,
        sizes.fifo,
        sizes.bitstream,
    ];
    if !matches!(depth, 8 | 10) {
        assert!(matches!(status, Status::BitDepth));
        assert_eq!(actual, UNTOUCHED);
        return false;
    }
    if !(16..=4096).contains(&width) || !(16..=4096).contains(&height) || width * height > 8_912_896
    {
        assert!(matches!(status, Status::Size));
        assert_eq!(actual, UNTOUCHED);
        return false;
    }
    assert!(matches!(status, Status::Ok));

    // Count 16-row groups and 64-byte motion units. Compute the scratch
    // budgets in bits and round once to whole 16 KiB pages.
    let stripe = if depth == 8 { 128 } else { 96 };
    let columns = width.div_ceil(stripe);
    let groups = height.div_ceil(16);
    let motion = (columns * stripe).div_ceil(64);
    let samples = columns * stripe * groups * 16;
    let base = samples.min(1 << 20);
    let extra = if depth == 8 { 4 } else { 5 };
    let pages = |bits: u32| bits.div_ceil(8 * 16384) * 16384;
    let expected = [
        columns,
        groups * 24,
        groups * 3072,
        groups * 2048,
        columns * groups * 3072,
        motion * 64,
        motion * 256 * groups.div_ceil(4),
        pages(samples * 3),
        pages(samples * 12),
        65536,
        pages(base * 12 + (samples - base) * extra),
    ];
    assert_eq!(actual, expected, "{width}x{height} at depth {depth}");
    true
}

#[test]
fn caller_storage_at_every_stripe_and_row_boundary() {
    let status = write_sizes(16, 16, 8, None);
    assert!(matches!(status, Status::Argument));
    for (width, height, depth) in [
        (16, 16, 9),
        (15, 16, 8),
        (16, 0, 10),
        (u32::MAX, u32::MAX, 8),
        (16, 4097, 10),
    ] {
        assert!(!check(width, height, depth));
    }
    for depth in [8, 10] {
        for width in 16..=4096 {
            for row in (16..=4096).step_by(16) {
                for height in row..=(row + 1).min(4096) {
                    if check(width, height, depth) && height > 16 {
                        assert!(check(width, height - 1, depth));
                    }
                }
            }
        }
    }
}
