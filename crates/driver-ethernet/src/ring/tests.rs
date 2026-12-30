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
    let frame = super::received(0xc040, 0);
    assert!(frame.complete && frame.bytes == 64);
    assert!(!super::received(0x8040, 0).complete && !super::received(0x4040, 0).complete);
}

#[test]
fn receive_packets() {
    assert!(super::checksum(0).flags == 0 && super::checksum(3 << 22).sum == 65535);
}
