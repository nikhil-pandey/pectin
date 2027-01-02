//! Argument records and texture lifetimes from tests/graphics/test_arguments.c at 3ed2fff8.
use super::{TextureEntry, TextureTable, write_word};
use crate::encoder::{Record, argument_field, argument_offset, record};
use std::vec;

// Mirror the Objective-C caller's nil check before applying the Rust offset.
fn address(base: *mut u8, field: Record) -> *mut u8 {
    if base.is_null() || !field.valid {
        return core::ptr::null_mut();
    }
    base.wrapping_add(field.offset)
}

#[test]
fn unaligned_records_and_overflow() {
    let mut bytes = [0_u8; 1024];
    let buffer = bytes.as_mut_ptr();
    let length = bytes.len();
    let slot = |offset, index| argument_field(None, length, offset, index, 8);
    let field = |offset, relative, size| record(length, offset, relative, 1, size);
    let null = core::ptr::null_mut();
    assert_eq!(argument_offset(7, 1, 512, false), 519);
    assert_eq!(argument_offset(7, usize::MAX, 512, false), usize::MAX);
    assert_eq!(argument_offset(usize::MAX - 100, 1, 512, false), usize::MAX);
    assert!(address(null, slot(0, 0)).is_null());
    assert!(address(buffer, slot(usize::MAX, 0)).is_null());
    assert!(address(buffer, slot(0, usize::MAX)).is_null());
    assert_eq!(
        address(buffer, field(24, 992, 8)),
        buffer.wrapping_add(1016)
    );
    assert!(address(buffer, field(24, 993, 8)).is_null());
    assert!(address(buffer, field(24, usize::MAX, 8)).is_null());
    assert!(address(buffer, field(1025, 0, 0)).is_null());
    assert!(address(null, field(0, 0, 8)).is_null());
    for base in 0..length {
        let count = (length - base) / 8;
        assert!(address(buffer, slot(base, count)).is_null());
        for index in 0..count {
            let offset = base + 8 * index;
            let pointer = address(buffer, slot(base, index));
            assert_eq!(pointer, buffer.wrapping_add(offset));
            let value = 0x1122334455667788 + index as u64;
            // SAFETY: The independent count and pointer check prove the
            // word fits the exclusively owned array, even at odd offsets.
            unsafe { write_word(pointer, value) };
            assert_eq!(bytes[offset..offset + 8], value.to_ne_bytes());
        }
    }
}

#[test]
fn texture_generation_reuse_and_retirement() {
    let mut table = TextureTable {
        issued: 0,
        slots: [TextureEntry::default(); 4096],
    };
    let mut storage = vec![0_u32; 65536];
    let objects = storage.as_mut_ptr();
    let mut previous = 0;
    for n in 2..65536 {
        let object = objects.wrapping_add(n).cast();
        let token = table.publish(object);
        let slot = n % 4096;
        let generation = n / 4096;
        let expected = 0x5241565900000000 + (generation.max(1) * 4096 + slot.max(1)) as u64;
        assert_eq!(token, expected);
        assert_eq!(table.find(token), object);
        assert!(table.find(token ^ (1 << 42)).is_null());
        if n >= 8192 {
            assert!(table.find(token - 4096).is_null());
        }
        if slot == 1 {
            assert_eq!(previous, token);
            table.retire(previous, objects.wrapping_add(n - 1).cast());
            assert_eq!(table.find(token), object);
        }
        previous = token;
    }
    table.retire(previous, objects.wrapping_add(65535).cast());
    assert!(table.find(previous).is_null());
    table.issued = u32::MAX - 2;
    assert_eq!(table.publish(objects.cast()), 0x52415659ffffffff);
    assert_eq!(table.publish(objects.cast()), 0x5241565900001001);
}
