//! Standalone assertions from tests/drivers/ethernet_host_test.cpp that the
//! production batch interfaces consume internally.
#![forbid(unsafe_code)]

#[test]
fn rings() {
    for head in 0..512 {
        for tail in 0..512 {
            assert_eq!(
                super::available(head, tail, 511),
                511 - ((512 + head - tail) % 512)
            );
        }
    }
}
