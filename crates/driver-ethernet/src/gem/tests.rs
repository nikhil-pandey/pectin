//! Negotiated mode assertions from link() in tests/drivers/ethernet_host_test.cpp.
#![forbid(unsafe_code)]

use super::{Mode, negotiated};

#[test]
fn link() {
    let previous = Mode {
        mbps: 100,
        full: false,
    };
    assert!(negotiated(-1, previous).mbps == 100 && !negotiated(0xffff, previous).full);
    assert!(negotiated(2 << 8, previous).mbps == 10 && negotiated(2 << 8, previous).full);
    assert!(negotiated(3 << 8, previous).mbps == 100 && !negotiated(3 << 8, previous).full);
    assert!(negotiated(7 << 8, previous).mbps == 1000 && negotiated(7 << 8, previous).full);
}
