//! UART queue workload from tests/drivers/header_test.cpp.
use super::{CAPACITY, Cursor};
use crate::line::{queue_flags, receive_event};

#[test]
fn receive_events() {
    assert_eq!(receive_event(0x872), 26 << 2);
    assert_eq!(receive_event(0x221), 24 << 2);
    assert_eq!(receive_event(0x1ff), 23 << 2);
}

#[test]
fn fill_wrap_and_drain() {
    let mut cursor = Cursor { first: 0, count: 0 };
    let mut bytes = [0_u16; CAPACITY as usize];
    for i in 0..CAPACITY {
        bytes[cursor.push() as usize] = u16::from(i as u8);
    }
    assert_ne!(queue_flags(cursor.count, CAPACITY) & 0x0080_0000, 0);
    for i in 0..150 {
        assert_eq!(cursor.pop(bytes[cursor.first as usize]), i as u8);
        bytes[cursor.push() as usize] = i;
    }
    for i in 0..CAPACITY {
        assert_eq!(cursor.pop(bytes[cursor.first as usize]), (i + 150) as u8);
    }
    assert_ne!(queue_flags(cursor.count, CAPACITY) & 0x0400_0000, 0);
}
