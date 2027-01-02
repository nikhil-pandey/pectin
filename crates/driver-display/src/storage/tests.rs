// SPDX-License-Identifier: MIT
//! Descriptor, rollback and mode-change cases from scanout_storage_test.cpp at e5c011b2.
use super::{Buffers, Storage};
use std::{string::String, vec::Vec};

const LIMIT: usize = 36 * 1024 * 1024;
const ALIGNMENT: usize = 65536;
const PHYSICAL: u64 = 0x123450000;

#[derive(Default, PartialEq)]
enum Failure {
    #[default]
    None,
    Allocation,
    Prepare,
    NoSegment,
    ShortSegment,
    Misaligned,
    NoMapping,
}

#[derive(Default)]
struct Mock {
    failure: Failure,
    descriptor: u8,
    bytes: Vec<u8>,
    calls: String,
    zeroed: usize,
}

impl Mock {
    fn handle(&self) -> usize {
        core::ptr::from_ref(&self.descriptor).addr()
    }
}

impl Buffers for Mock {
    type Descriptor = usize;

    fn allocate(&mut self, flags: u32, capacity: usize, alignment: usize) -> Option<usize> {
        self.calls.push_str("alloc ");
        assert_eq!(flags, 0x413);
        assert_eq!(alignment, ALIGNMENT);
        if self.failure == Failure::Allocation {
            return None;
        }
        self.bytes.clear();
        self.bytes.resize(capacity, 0x7f);
        self.zeroed = capacity;
        Some(self.handle())
    }

    fn prepare(&mut self, descriptor: usize, direction: u32) -> i32 {
        assert_eq!(descriptor, self.handle());
        assert_eq!(direction, 3);
        self.calls.push_str("prepare ");
        if self.failure == Failure::Prepare {
            -1
        } else {
            0
        }
    }

    fn segment(&mut self, descriptor: usize, offset: u64, options: u32) -> (u64, u64) {
        assert_eq!(descriptor, self.handle());
        assert_eq!((offset, options), (0, 0));
        self.calls.push_str("segment ");
        let length = self.bytes.len() as u64 - u64::from(self.failure == Failure::ShortSegment);
        let address = match self.failure {
            Failure::NoSegment => 0,
            Failure::Misaligned => PHYSICAL + 16384,
            _ => PHYSICAL,
        };
        (address, length)
    }

    fn mapping(&mut self, descriptor: usize) -> usize {
        assert_eq!(descriptor, self.handle());
        self.calls.push_str("mapping ");
        if self.failure == Failure::NoMapping {
            return 0;
        }
        self.bytes.as_ptr().addr()
    }

    fn zero(&mut self, pixels: usize, bytes: usize) {
        assert_eq!(pixels, self.bytes.as_ptr().addr());
        assert_eq!(bytes, self.zeroed);
        self.calls.push_str("zero ");
        self.bytes[..bytes].fill(0);
    }

    fn barrier(&mut self) {
        assert!(self.bytes[..self.zeroed].iter().all(|byte| *byte == 0));
        self.calls.push_str("barrier ");
    }

    fn complete(&mut self, descriptor: usize, direction: u32) {
        assert_eq!(descriptor, self.handle());
        assert_eq!(direction, 3);
        self.calls.push_str("complete ");
    }

    fn release(&mut self, descriptor: usize) {
        assert_eq!(descriptor, self.handle());
        self.calls.push_str("release ");
    }
}

fn check_empty(storage: &Storage<usize>) {
    assert!(!storage.valid());
    assert!(storage.descriptor.is_none());
    assert_eq!((storage.physical, storage.pixels, storage.size), (0, 0, 0));
}

#[test]
fn allocation_rollback_and_release() {
    let mut mock = Mock::default();
    let mut storage = Storage::EMPTY;
    check_empty(&storage);
    storage.release(&mut mock);
    assert!(!storage.allocate(&mut mock, 0, ALIGNMENT));
    assert!(!storage.allocate(&mut mock, LIMIT + 1, ALIGNMENT));
    assert!(!storage.allocate(&mut mock, usize::MAX, ALIGNMENT));
    assert!(!storage.allocate(&mut mock, 1, 0));
    assert!(!storage.allocate(&mut mock, 1, 3));
    check_empty(&storage);
    assert!(mock.calls.is_empty());

    for (failure, calls) in [
        (Failure::Allocation, "alloc "),
        (Failure::Prepare, "alloc prepare release "),
        (
            Failure::NoSegment,
            "alloc prepare segment complete release ",
        ),
        (
            Failure::ShortSegment,
            "alloc prepare segment complete release ",
        ),
        (
            Failure::Misaligned,
            "alloc prepare segment complete release ",
        ),
        (
            Failure::NoMapping,
            "alloc prepare segment mapping complete release ",
        ),
    ] {
        mock.calls.clear();
        mock.failure = failure;
        assert!(!storage.allocate(&mut mock, 1, ALIGNMENT));
        check_empty(&storage);
        storage.release(&mut mock);
        assert_eq!(mock.calls, calls);
    }

    for (request, capacity) in [(1, 16384), (16384, 16384), (16385, 32768), (LIMIT, LIMIT)] {
        mock.calls.clear();
        mock.failure = Failure::None;
        assert!(storage.allocate(&mut mock, request, ALIGNMENT));
        assert!(storage.valid());
        assert_eq!(mock.calls, "alloc prepare segment mapping zero barrier ");
        assert_eq!(mock.bytes.len(), capacity);
        mock.bytes[0] = 0xac;
        assert!(!storage.allocate(&mut mock, 1, ALIGNMENT));
        assert_eq!(storage.descriptor, Some(mock.handle()));
        assert_eq!(storage.physical, PHYSICAL);
        assert_eq!(storage.pixels, mock.bytes.as_ptr().addr());
        assert_eq!(storage.size, capacity);
        assert_eq!(mock.bytes[0], 0xac);
        storage.release(&mut mock);
        check_empty(&storage);
        storage.release(&mut mock);
        assert_eq!(
            mock.calls,
            "alloc prepare segment mapping zero barrier complete release "
        );
    }

    // A mode switch blanks the requested picture without moving the reservation.
    const LARGEST: usize = 4096 * 2160 * 4;
    assert!(!storage.fits(1));
    storage.clear(&mut mock, 1);
    assert!(storage.allocate(&mut mock, LARGEST, ALIGNMENT));
    let reservation = |s: &Storage<usize>| (s.descriptor, s.physical, s.pixels, s.size);
    let reserved = reservation(&storage);
    for bytes in [2560 * 1080 * 4, 3840 * 2160 * 4, LARGEST, 1920 * 1080 * 4] {
        assert!(storage.fits(bytes));
        mock.bytes.fill(0x7f);
        mock.calls.clear();
        mock.zeroed = bytes;
        storage.clear(&mut mock, bytes);
        assert_eq!(mock.calls, "zero barrier ");
        assert!(bytes == mock.bytes.len() || mock.bytes[bytes] == 0x7f);
        assert_eq!(reservation(&storage), reserved);
    }
    mock.calls.clear();
    assert!(!storage.fits(0) && !storage.fits(storage.size + 1));
    storage.clear(&mut mock, 0);
    storage.clear(&mut mock, storage.size + 1);
    assert!(mock.calls.is_empty());
    storage.release(&mut mock);
}
