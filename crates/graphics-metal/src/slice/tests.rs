//! Chained fixup words recorded from the SDK bitfields in tests/metal/test_slice.cpp at 8b9bac3b.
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
    ) = (
        0x0002400000000018, // size, page size and DYLD_CHAINED_PTR_64
        0x0000000100000020, // segment offset
        0x0000000100000000, // one page, starting at zero
        0x8020000010010203, // bind ordinal 0x10203, addend 16, next 4
        0x00000ab123456789, // rebase target 0x123456789, high8 0xab
        0x000c400000000018, // converted starts with DYLD_CHAINED_PTR_ARM64E_USERLAND24
        0x4010001000010203, // arm64e bind with next 2
        0x0005580123456789, // arm64e rebase
        0xffff000100000000, // DYLD_CHAINED_PTR_START_NONE
        0x8000000100000000, // DYLD_CHAINED_PTR_START_MULTI
        0x8008000010010203, // bind with next 1
    );

    // Check the recorded layouts independently of the converter's field helpers.
    assert_eq!(header, 24 | (16384 << 32) | (2 << 48));
    assert_eq!(offset, DATA.vmaddr);
    assert_eq!(pages, 1 << 32);
    let bind = (1_u64 << 63) | (16 << 24) | 0x10203;
    assert_eq!(symbol, bind | (4 << 51));
    assert_eq!(address, 0x123456789 | (0xab << 36));
    assert_eq!(converted_header, 24 | (16384 << 32) | (12 << 48));
    assert_eq!(bound, (1 << 62) | (2 << 51) | (16 << 32) | 0x10203);
    assert_eq!(target, 0x123456789 | (0xab << 43));
    assert_eq!(no_chain, pages | (0xffff << 48));
    assert_eq!(multiple_chains, pages | (0x8000 << 48));
    assert_eq!(odd_stride, bind | (1 << 51));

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
