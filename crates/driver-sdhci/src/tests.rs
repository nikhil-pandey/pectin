//! Cases from tests/drivers/sdhci_host_test.cpp and partition_host_test.cpp.
#![forbid(unsafe_code)]

use crate::{bus, card_layout};

#[test]
fn current_limits() {
    for current in 0..=u8::MAX {
        let expected = if current & 8 != 0 {
            3
        } else if current & 4 != 0 {
            2
        } else if current & 2 != 0 {
            1
        } else {
            0
        };
        assert_eq!(bus::limit(current), expected, "CMD6 group 4 {current:#04x}");
    }
}

#[test]
fn partition_checksum() {
    assert_eq!(card_layout::checksum(b"123456789"), 0xcbf4_3926);
}
