//! The whole, split and clipped buffers from tests/drivers/request_host_test.cpp
//! at 0022adac. Use the same descriptor lookup with native Rust methods.
use super::query;
use core::{cell::Cell, ptr};

const PAGE: u64 = 16_384;
const BASE: u64 = 0x4000_0000;
const LIMIT: u64 = 512 * 1024;
const _: () = assert!(super::GET_PHYSICAL_SEGMENT == 43);
type Method = fn(&Buffer<'_>, u64, &mut u64, u32) -> u64;

// Pin the original fixture's slot independently of the production index.
const fn table(method: Method) -> [Method; 44] {
    let mut methods: [Method; 44] = [|_, _, _, _| unreachable!(); 44];
    methods[43] = method;
    methods
}

static WHOLE: [Method; 44] = table(general);
static WRAPPED: [Method; 44] = table(sub);

#[repr(C)]
struct Buffer<'a> {
    methods: &'static [Method; 44],
    parent: Option<&'a Buffer<'a>>,
    start: u64,
    length: u64,
    wrapped: &'a Cell<u32>,
}

impl Buffer<'_> {
    fn part(&self, start: u64, length: u64) -> Buffer<'_> {
        Buffer {
            methods: &WRAPPED,
            parent: Some(self),
            start,
            length,
            wrapped: self.wrapped,
        }
    }

    fn ask(&self, offset: u64) -> (u64, u64) {
        let descriptor = ptr::from_ref(self).cast_mut().cast();
        // The end probe must observe an explicit zero from the method.
        let mut length = u64::from(offset == self.length);
        // SAFETY: Buffer starts with the address of a static table of Rust
        // methods. Its parents remain live and the descriptor is read only.
        let address = unsafe {
            query(descriptor, |get: Method, options| {
                get(self, offset, &mut length, options)
            })
        };
        (address, length)
    }
}

// Each physical page is separated from the next by a page-sized gap.
fn general(buffer: &Buffer<'_>, offset: u64, length: &mut u64, _: u32) -> u64 {
    *length = 0;
    if offset >= buffer.length {
        return 0;
    }
    let at = buffer.start + offset;
    *length = (buffer.length - offset).min(PAGE - at % PAGE);
    BASE + at / PAGE * 2 * PAGE + at % PAGE
}

fn sub(buffer: &Buffer<'_>, offset: u64, length: &mut u64, options: u32) -> u64 {
    assert_ne!(options & 0x800, 0);
    buffer.wrapped.set(buffer.wrapped.get() + 1);
    *length = 0;
    if offset >= buffer.length {
        return 0;
    }
    let (address, available) = buffer.parent.unwrap().ask(buffer.start + offset);
    *length = available.min(buffer.length - offset);
    address
}

fn walk(buffer: &Buffer<'_>, original: &Buffer<'_>, start: u64) {
    let mut offset = 0;
    while offset < buffer.length {
        let (address, length) = buffer.ask(offset);
        assert_ne!(address, 0);
        assert!(length > 0 && length <= buffer.length - offset);
        let mut expected = 0;
        assert_eq!(address, general(original, start + offset, &mut expected, 0));
        assert!(length <= expected);
        offset += length;
    }
    assert_eq!(offset, buffer.length);
    assert_eq!(buffer.ask(offset), (0, 0));
}

#[test]
fn whole_split_and_clipped_descriptors() {
    for start in [0, 512, PAGE - 512] {
        let wrapped = Cell::new(0);
        let whole = Buffer {
            methods: &WHOLE,
            parent: None,
            start,
            length: 4 * LIMIT,
            wrapped: &wrapped,
        };
        walk(&whole, &whole, 0);
        assert_eq!(wrapped.get(), 0);
        for at in (0..whole.length).step_by(LIMIT as usize) {
            walk(&whole.part(at, LIMIT), &whole, at);
        }
        let clipped = whole.part(0, LIMIT + 3 * 512);
        walk(&clipped, &whole, 0);
        walk(&clipped.part(LIMIT, 3 * 512), &whole, LIMIT);
        assert_ne!(wrapped.get(), 0);
    }
}
