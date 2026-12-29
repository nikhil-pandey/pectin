//! tests/metal/test_slice.cpp checks these words with the SDK bitfields.
use super::{Segment, adapt_page, adapt_segment, prepare_slice};
use std::ops::Range;

#[test]
fn segment_offsets_bindings_rebases_and_invalid_records() {
    // The low 32 bits of the virtual address are also a valid file offset.
    const DATA: Segment = Segment {
        vmaddr: 0x1_0000_0020,
        fileoff: 64,
        filesize: 24,
    };
    const IMPORTS: u32 = 70_000;
    const FILE_SIZE: usize = 96;
    const STARTS: Range<usize> = FILE_SIZE..FILE_SIZE + 24;

    let (
        header,
        offset,
        pages,
        symbol,
        address,
        converted_header,
        bound,
        target,
        no_chain,
        multiple_chains,
        odd_stride,
    ) = include!("../../../../tests/metal/slice_words.inc");

    // As in the CLI, keep the starts record and file-backed segment in one buffer.
    let mut image = [0; FILE_SIZE + 24];
    let starts = &mut image[STARTS];
    starts[..8].copy_from_slice(&u64::to_le_bytes(header));
    starts[8..16].copy_from_slice(&32_u64.to_le_bytes());
    starts[16..24].copy_from_slice(&u64::to_le_bytes(pages));
    image[64..72].copy_from_slice(&u64::to_le_bytes(symbol));
    image[80..88].copy_from_slice(&u64::to_le_bytes(address));
    let original = image;
    assert!(adapt_segment(&mut image, DATA, STARTS, IMPORTS).is_err());
    assert_eq!(image[..FILE_SIZE], original[..FILE_SIZE]);

    image[STARTS][8..16].copy_from_slice(&u64::to_le_bytes(offset));
    adapt_segment(&mut image, DATA, STARTS, IMPORTS).unwrap();
    assert_eq!(image[STARTS][..8], u64::to_le_bytes(converted_header));
    assert_eq!(image[32..40], [0; 8]);
    assert_eq!(image[72..80], [0; 8]);
    assert_eq!(image[64..72], u64::to_le_bytes(bound));
    assert_eq!(image[80..88], u64::to_le_bytes(target));
    assert!(adapt_segment(&mut image, DATA, STARTS, IMPORTS).is_err());

    image[STARTS][..8].copy_from_slice(&u64::to_le_bytes(header));
    image[STARTS][16..24].copy_from_slice(&u64::to_le_bytes(no_chain));
    image[..FILE_SIZE].copy_from_slice(&original[..FILE_SIZE]);
    adapt_segment(&mut image, DATA, STARTS, IMPORTS).unwrap();
    assert_eq!(image[..FILE_SIZE], original[..FILE_SIZE]);
    image[STARTS][..8].copy_from_slice(&u64::to_le_bytes(header));
    image[STARTS][16..24].copy_from_slice(&u64::to_le_bytes(multiple_chains));
    assert!(adapt_segment(&mut image, DATA, STARTS, IMPORTS).is_err());

    let file = &mut image[..FILE_SIZE];
    assert!(adapt_page(file, 64, 1).is_err());
    assert!(adapt_page(file, 68, IMPORTS).is_err());
    assert!(adapt_page(&mut file[..80], 64, IMPORTS).is_err());
    file[64..72].copy_from_slice(&u64::to_le_bytes(odd_stride));
    assert!(adapt_page(file, 64, IMPORTS).is_err());
    assert!(prepare_slice(&mut file[..8]).is_err());
    assert!(prepare_slice(file).is_err());
}
