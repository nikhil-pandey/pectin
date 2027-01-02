//! RP1 request and controller isolation cases from header_test.cpp and rp1_test.cpp at 92d42049.
#![forbid(unsafe_code)]

use crate::requests::{RequestHeader, accepts, permits, valid};

// Use the public RP1IO.h operation and controller numbers independently of requests.rs.
#[test]
fn controller_access() {
    for op in 0..=9 {
        assert_eq!(accepts(1, op), matches!(op, 0 | 6));
        assert_eq!(accepts(2, op), matches!(op, 0 | 7));
        assert_eq!(accepts(0, op), op <= 5 || op == 8);
        assert!(permits(op, true, 501) && permits(op, false, 0));
        assert_eq!(permits(op, false, 501), op == 0);
    }
}

#[test]
fn request_fields() {
    let mut request = RequestHeader::default();
    assert!(!valid(0, &request));
    request.version = 1;
    assert!(valid(0, &request) && !valid(99, &request));

    request.timeout_ms = 1;
    assert!(valid(5, &request) && !valid(2, &request));
    request.timeout_ms = 1001;
    assert!(!valid(5, &request));
    request.timeout_ms = 0;

    request.target = 0x44;
    request.write_count = 1;
    request.read_count = 4;
    assert!(valid(6, &request));
    request.read_count = 257;
    assert!(!valid(6, &request));
    request.target = 0x78;
    request.read_count = 1;
    assert!(!valid(6, &request));

    request.target = 1;
    request.hz = 1_000_000;
    assert!(valid(7, &request));
    request.mode = 4;
    assert!(!valid(7, &request));
}
