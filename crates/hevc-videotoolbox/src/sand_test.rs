//! Guarded 8-bit and 10-bit SAND conversion and the macOS timing workload.
#![cfg(target_arch = "aarch64")]
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[allow(dead_code, reason = "SAND uses only the plane and frame layouts")]
mod engine_client;
#[path = "sand_test/guarded.rs"]
mod guarded;
mod neon;
mod sand;
mod sand_ffi;
#[cfg(not(test))]
#[path = "sand_test/timing.rs"]
mod timing;

use engine_client::{Planes, Sand};
use guarded::{Guarded, below, randomize};

const PADDING: u8 = 0xa5;

// Decode a single sample directly from its column, independently of bands
// and the NEON converter. x and y are absolute coordinates in this plane.
fn sample(p: &Sand, src: &[u8], plane: usize, x: usize, y: usize) -> u16 {
    let base = if plane == 0 { 0 } else { p.chroma as usize };
    let row = base + y * 128;
    if p.depth == 8 {
        return u16::from(src[row + x / 128 * p.pitch as usize + x % 128]);
    }
    let offset = row + x / 96 * p.pitch as usize + x % 96 / 3 * 4;
    let word = u32::from_le_bytes(src[offset..offset + 4].try_into().unwrap());
    ((word >> (10 * (x % 3)) & 1023) << 6) as u16
}

fn check_plane(round: u32, p: &Sand, src: &[u8], plane: usize, bytes: &[u8], stride: usize) {
    let line = p.width as usize * if p.depth == 8 { 1 } else { 2 };
    for (y, row) in bytes.chunks(stride).enumerate() {
        for x in 0..p.width as usize {
            let got = if p.depth == 8 {
                u16::from(row[x])
            } else {
                u16::from_le_bytes([row[2 * x], row[2 * x + 1]])
            };
            let expected = sample(p, src, plane, p.x as usize + x, (p.y as usize >> plane) + y);
            assert_eq!(
                got, expected,
                "round {round} depth {} plane {plane} at {x},{y}",
                p.depth
            );
        }
        // The last row ends at the guard page, with no trailing padding.
        assert!(
            row[line..].iter().all(|&b| b == PADDING),
            "round {round} wrote between lines"
        );
    }
}

#[allow(
    unsafe_code,
    reason = "Lend the guarded frame and disjoint output slices to the provider"
)]
fn convert(
    picture: &Sand,
    input: &[u8],
    output: &mut [&mut [u8]; 2],
    stride: [usize; 2],
    from: u32,
    to: u32,
) -> bool {
    assert!(picture.bytes <= input.len());
    let p = Sand {
        base: input.as_ptr(),
        ..*picture
    };
    if let Some(bands) = p.bands(stride, from, to) {
        for (plane, band) in output.iter().zip(bands) {
            assert!(band.output_offset + band.output_size <= plane.len());
        }
    }
    let planes = Planes {
        plane: output.each_mut().map(|bytes| bytes.as_mut_ptr().cast()),
        stride,
    };
    // SAFETY: Each accepted band fits its exclusive slice. Rejected geometry
    // returns before any memory access. The initialized input stays live throughout.
    unsafe { sand_ffi::convert(&p, &planes, from, to) }
}

fn picture(round: u32, check_whole: bool) -> usize {
    let depth = if round & 1 == 0 { 8 } else { 10 };
    let coded_width = 2 + 2 * below(400);
    let coded_height = 2 + 2 * below(90);
    let columns = coded_width.div_ceil(if depth == 8 { 128 } else { 96 });
    let x = 2 * below(coded_width / 2);
    let y = 2 * below(coded_height / 2);
    let width = 2 + 2 * below((coded_width - x) / 2);
    let height = 2 + 2 * below((coded_height - y) / 2);
    let rows = coded_height + below(9);
    let chroma = rows * 128;
    let pitch = (rows + coded_height / 2 + below(5)) * 128;
    let bytes = ((columns - 1) * pitch + chroma + coded_height / 2 * 128) as usize;
    let mut input = Guarded::new(bytes);
    let src = input.bytes();
    randomize(src);
    let p = Sand {
        base: core::ptr::null(),
        bytes,
        pitch,
        chroma,
        depth,
        x,
        y,
        width,
        height,
    };
    let line = width as usize * if depth == 8 { 1 } else { 2 };
    let stride: [usize; 2] = core::array::from_fn(|_| line + (below(3) * 2 * below(40)) as usize);
    let sizes = [0, 1].map(|k| stride[k] * ((height as usize >> k) - 1) + line);
    let mut buffers = sizes.map(Guarded::new);
    let mut out = buffers.each_mut().map(Guarded::bytes);
    for plane in &mut out {
        plane.fill(PADDING);
    }

    let mut from = 0;
    while from < height {
        let to = (from + 2 + 2 * below(40)).min(height);
        assert!(
            convert(&p, src, &mut out, stride, from, to),
            "round {round}"
        );
        from = to;
    }
    if check_whole {
        let mut whole = sizes.map(|size| vec![PADDING; size]);
        assert!(convert(
            &p,
            src,
            &mut whole.each_mut().map(Vec::as_mut_slice),
            stride,
            0,
            height
        ));
        for k in 0..2 {
            assert!(
                out[k] == whole[k],
                "round {round} full-frame mismatch on plane {k}"
            );
        }
    }
    for k in 0..2 {
        check_plane(round, &p, src, k, out[k], stride[k]);
    }

    for invalid in [
        Sand { bytes: 0, ..p },
        Sand {
            width: width + 4096,
            ..p
        },
        Sand {
            height: height + 4096,
            ..p
        },
    ] {
        assert!(
            !convert(&invalid, src, &mut out, stride, 0, invalid.height),
            "round {round} accepted {} bytes, {}x{}",
            invalid.bytes,
            invalid.width,
            invalid.height
        );
    }
    width as usize * (height + height / 2) as usize
}

fn compare(rounds: u32, check_whole: bool) {
    guarded::srandom(11);
    let samples: usize = (0..rounds).map(|round| picture(round, check_whole)).sum();
    println!(
        "  {rounds} random pictures, {samples} samples equal to the plain version, nothing touched outside"
    );
}

#[test]
fn guarded_pictures() {
    // Both original processes seeded their geometry stream separately.
    compare(4000, false);
    compare(4000, true);
}

#[cfg(not(test))]
#[allow(unsafe_code, reason = "Preserve sand.m's native atoi argument parsing")]
fn rounds(value: std::ffi::OsString) -> u32 {
    // SAFETY: stdlib.h takes a terminated argument and returns a C int.
    unsafe extern "C" {
        fn atoi(value: *const core::ffi::c_char) -> i32;
    }
    let argument = std::ffi::CString::new(value.as_encoded_bytes()).unwrap();
    // SAFETY: The argument remains valid throughout the read.
    unsafe { atoi(argument.as_ptr()) as u32 }
}

#[cfg(not(test))]
fn main() {
    let mut args = std::env::args_os().skip(1);
    compare(args.next().map_or(4000, rounds), false);
    if args.next().is_none() {
        timing::run();
    }
}
