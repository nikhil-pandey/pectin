//! Board revisions and PectinTypes.bundle colors from tests/drivers/product_name_test.cpp at 8b9bac3b.
use super::{BoardRevision, decode_chip_revision};
use core::ffi::CStr;

#[test]
fn product_names_housing_colors_and_chip_revisions() {
    for (revision, name, color) in [
        (0xd04190, c"Raspberry Pi 500 (Rev 1.0)", 25),
        (0xe04190, c"Raspberry Pi 500+ (Rev 1.0)", 281),
        (0xe04171, c"Raspberry Pi 5 (Model B, Rev 1.1)", 23),
        (0xe04180, c"Raspberry Pi CM5 (eMMC, Rev 1.0)", 24),
        (0xe041a0, c"Raspberry Pi CM5 (Lite, Rev 1.0)", 26),
    ] {
        let board = BoardRevision::decode(revision).unwrap();
        let mut output = [0_u8; 96];
        board.format_product_name(&mut output);
        assert_eq!(CStr::from_bytes_until_nul(&output).unwrap(), name);
        assert_eq!(board.format_housing_color(), [0, 0, 0, color]);
    }
    // Pin controller cases from tests/drivers/platform_host_test.cpp at 52d928b2.
    assert!(!super::is_d0(0xd04170));
    assert!(super::is_d0(0xd04171));
    assert!(super::is_d0(0x180));
    assert!(super::is_d0(0x1a0));
    assert!(BoardRevision::decode(0).is_none());
    assert_eq!(decode_chip_revision(0x27120021), Some(0x21));
    assert_eq!(decode_chip_revision(0x27120030), Some(0x30));
    assert_eq!(decode_chip_revision(0), None);
    assert_eq!(decode_chip_revision(u32::MAX), None);
}
