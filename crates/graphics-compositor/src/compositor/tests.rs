//! CPU upload layouts from tests/graphics/upload_parity.c at 3af8a84c.
use super::{Image, Layout, bytes_per_pixel};

// Table in mfws.h format order, with the two out-of-range cases at either end.
const BPP: [u32; 19] = [4, 4, 4, 1, 2, 4, 8, 8, 16, 4, 4, 8, 4, 2, 2, 1, 2, 4, 4];
const LIMIT: u32 = 64 << 20;

pub(crate) fn bpp(fmt: i32) -> u32 {
    BPP[(fmt + 1) as usize]
}

pub(crate) fn second(image: Image) -> (u32, u32) {
    match image.fmt {
        14 => (image.chroma_width.wrapping_mul(2), image.chroma_height),
        15 => (image.chroma_width.wrapping_mul(4), image.chroma_height),
        _ => (image.width, image.height),
    }
}

pub(crate) fn expected_layout(image: Image) -> Option<Layout> {
    let bytes = u64::from(image.width) * u64::from(bpp(image.fmt));
    if bytes > u64::from(LIMIT) {
        return None;
    }
    let pitch = bytes.next_multiple_of(4);
    let first = pitch * u64::from(image.height);
    if first > u64::from(LIMIT) {
        return None;
    }
    let mut size = first.next_multiple_of(16);
    let mut offset = 0;
    let mut second_pitch = 0;
    if matches!(image.fmt, 8 | 14 | 15) {
        let (width, rows) = second(image);
        offset = size as u32;
        second_pitch = (u64::from(width).next_multiple_of(4)) as u32;
        size += (u64::from(second_pitch) * u64::from(rows)).next_multiple_of(16);
    }
    Some(Layout {
        pitch: pitch as u32,
        offset,
        second_pitch,
        size: if size <= u64::from(LIMIT) { size } else { 0 },
    })
}

pub(crate) fn images() -> impl Iterator<Item = Image> {
    (-1..=17).flat_map(|fmt| {
        let limit = LIMIT / bpp(fmt);
        let widths = [
            0,
            1,
            2,
            3,
            4,
            7,
            16,
            31,
            limit - 1,
            limit,
            limit + 1,
            u32::MAX,
        ];
        widths.into_iter().flat_map(move |width| {
            [0, 1, 3, 7, u32::MAX].into_iter().map(move |height| Image {
                width,
                height,
                fmt,
                chroma_width: width / 2 + 1,
                chroma_height: height / 2 + 1,
            })
        })
    })
}

#[test]
fn plane_sizes_and_alignment() {
    for fmt in -1..=17 {
        assert_eq!(bytes_per_pixel(fmt), bpp(fmt));
    }
    for image in images() {
        // The old output pointers retained their sentinels on early failure.
        // A size of zero after computing plane 1 still publishes the pitches.
        let fields = |layout: Option<Layout>| {
            layout.map_or([1, 2, 3], |l| [l.pitch, l.offset, l.second_pitch])
        };
        let bytes = |layout: Option<Layout>| layout.map_or(0, |l| l.size);
        let expected = expected_layout(image);
        let actual = image.layout();
        assert_eq!(
            actual.as_ref().map(|l| l.size),
            expected.as_ref().map(|l| l.size)
        );
        assert_eq!(fields(actual), fields(expected));
        assert_eq!(bytes(image.layout()), bytes(expected_layout(image)));
        assert_eq!((image.second_bytes(), image.second_rows()), second(image));
    }
}
