//! Page arena and submission cases from tests/drivers/gpu_host_test.cpp at ed9a47f7.
#![forbid(unsafe_code)]

use crate::memory::{Arena, Bounds, PageRange, TOKENS, index_pages, resolve};
use crate::submission::{
    Commands, Conversion, DisplayMapping, Endpoints, Mapping, ScreenBuffer, completion, conversion,
    find_conversion, mapping, needs_conversion, submit_valid,
};

const BASE: u32 = 4096;
const LIMIT: u32 = (1 << 20) - 16;

// The native arena lends only the initialized prefix of the hole table.
struct Pages<const CAPACITY: usize> {
    arena: Arena,
    holes: [PageRange; CAPACITY],
}

impl<const CAPACITY: usize> Pages<CAPACITY> {
    fn new() -> Self {
        Self {
            arena: Arena {
                used: 0,
                frontier: BASE,
                lost: 0,
            },
            holes: [PageRange::default(); CAPACITY],
        }
    }

    fn take(&mut self, count: u32) -> PageRange {
        let used = self.arena.used as usize;
        self.arena.take(&mut self.holes[..used], count, LIMIT)
    }

    fn give(&mut self, range: PageRange) {
        let used = self.arena.used as usize;
        if let Some(hole) = self
            .arena
            .give(&mut self.holes[..used], range, CAPACITY as u32)
        {
            self.holes[self.arena.used as usize - 1] = hole;
        }
    }
}

#[test]
fn pages() {
    let mut table = Pages::<512>::new();
    assert_eq!(table.take(0).first, 0);
    assert_eq!(table.take(u32::MAX).first, 0);
    let a = table.take(1);
    let b = table.take(31);
    let c = table.take(15);
    let d = table.take(17);
    assert_eq!((a.first, a.end - a.first), (4096, 16));
    assert_eq!((b.first, b.end - b.first), (a.end, 32));
    table.give(c);
    table.give(a);
    assert_eq!(table.take(7).first, c.first);
    table.give(c);
    table.give(b);
    assert_eq!(table.arena.used, 1);
    assert_eq!((table.holes[0].first, table.holes[0].end), (a.first, c.end));
    let low = table.take(18);
    assert_eq!((low.first, table.holes[0].first), (a.first, low.end));
    table.give(d);
    assert_eq!((table.arena.used, table.arena.frontier), (0, low.end));
    table.give(low);
    assert_eq!(table.arena.frontier, BASE);
    assert_eq!(table.take(LIMIT - BASE).first, 0);
    let full = table.take(LIMIT - BASE - 16);
    assert_ne!(full.first, 0);
    assert_eq!(table.take(1).first, 0);
    table.give(full);
    assert_eq!(table.arena.frontier, BASE);

    // Releasing every other buffer of a busy desktop leaves 600 holes.
    fn churn<const CAPACITY: usize>() -> Arena {
        let mut table = Pages::<CAPACITY>::new();
        let live: [PageRange; 1200] = core::array::from_fn(|i| table.take(16 + 16 * i as u32 % 48));
        for &range in live.iter().step_by(2) {
            table.give(range);
        }
        table.arena
    }
    let small = churn::<512>();
    assert!(small.used == 512 && small.lost != 0);
    let enough = churn::<8192>();
    assert!(enough.used == 600 && enough.lost == 0);
}

// Independent slot and address reuse from gpu_host_test.cpp at 9d15ab38.
// Dispatch a bin span through the production endpoint and authorization path.
pub(super) fn address_reuse(entries: &mut [u16; TOKENS]) {
    const SLOTS: usize = 8192;
    type Buffers = [Option<(u32, u32)>; SLOTS];

    fn endpoints(commands: &Commands) -> Endpoints<'_> {
        Endpoints {
            commands: Some(commands),
            method: 5,
            first: 0,
            second: 0,
        }
    }

    fn bounds(buffers: &Buffers, slot: u16) -> Bounds {
        let buffer = buffers[usize::from(slot)];
        let (base, size) = buffer.unwrap_or_default();
        Bounds {
            base,
            size: size.into(),
            used: buffer.is_some(),
        }
    }

    let find = |entries: &[u16; TOKENS], buffers: &Buffers, va, bytes| {
        let span = Commands {
            bin: va,
            bin_end: va + bytes,
            render: 0,
            render_end: 0,
            tiles: 0,
            bytes: 0,
            state: 0,
        };
        let mut selected = None;
        let found = endpoints(&span).validate(
            1,
            |address, length| {
                resolve(
                    entries,
                    SLOTS as u32,
                    address.into(),
                    length.into(),
                    |slot| bounds(buffers, slot),
                )
            },
            |_, slot, _| {
                selected = Some(usize::from(slot));
                Some(0)
            },
            None,
        );
        if found { selected } else { None }
    };

    entries.fill(0);
    let mut buffers: Buffers = [None; SLOTS];
    let mut owners = [0usize; SLOTS];
    let mut arena = Pages::<512>::new();
    let first = arena.take(19);
    let last = arena.take(16);
    let a = first.first * 4096;
    let b = last.first * 4096;
    assert_eq!(find(entries, &buffers, a, 1), None);
    buffers[0] = Some((a, 73729));
    owners[0] = 1;
    buffers[8191] = Some((b, 65536));
    owners[8191] = 2;
    index_pages(entries, first, Some(0));
    index_pages(entries, last, Some(8191));
    assert_eq!(find(entries, &buffers, a, 73729), Some(0));
    assert_eq!(find(entries, &buffers, a + 65535, 2), Some(0));
    assert_eq!(find(entries, &buffers, a + 73728, 1), Some(0));
    assert_eq!(find(entries, &buffers, a + 73728, 2), None);
    assert_eq!(find(entries, &buffers, a + 73729, 1), None);
    assert_eq!(find(entries, &buffers, b - 1, 1), None);
    assert_eq!(find(entries, &buffers, b, 65536), Some(8191));
    assert_eq!(find(entries, &buffers, b, 65537), None);

    // Only slot zero belongs to client 1. A render-only job ignores the tile span.
    let valid = |[bin, bin_end, render, render_end, tiles, bytes, state]: [u32; 7]| {
        let commands = Commands {
            bin,
            bin_end,
            render,
            render_end,
            tiles,
            bytes,
            state,
        };
        endpoints(&commands).validate(
            1,
            |address, bytes| {
                resolve(
                    entries,
                    SLOTS as u32,
                    address.into(),
                    bytes.into(),
                    |slot| bounds(&buffers, slot),
                )
            },
            |owner, slot, _| (owners[usize::from(slot)] == owner).then_some(0),
            None,
        )
    };
    assert!(valid([a, a + 256, a + 256, a + 272, a + 65536, 8193, 0]));
    assert!(!valid([a, a + 1, 0, 0, b, 1, 0]));
    assert!(valid([0, 0, a, a + 1, b, 1, 0]));
    assert!(!valid([a, a + 1, b, b + 1, 0, 0, 0]));
    assert!(!valid([a, a - 1, 0, 0, 0, 0, 0]));
    assert!(!valid([a, a, a, a, 0, 0, 0]));

    index_pages(entries, first, None);
    arena.give(first);
    assert_eq!(find(entries, &buffers, a, 1), None);
    assert_eq!(find(entries, &buffers, a + 65536, 1), None);
    assert_eq!(find(entries, &buffers, b, 1), Some(8191));
    let reused = arena.take(1);
    assert_eq!(reused.first, first.first);
    buffers[42] = Some((a, 100));
    owners[42] = 2;
    index_pages(entries, reused, Some(42));
    assert!(!find(entries, &buffers, a, 1).is_some_and(|slot| owners[slot] == 1));
    assert_eq!(find(entries, &buffers, a, 100), Some(42));
    assert_eq!(find(entries, &buffers, a, 101), None);
    assert_eq!(find(entries, &buffers, a + 65536, 1), None);
    buffers[42] = None;
    assert_eq!(find(entries, &buffers, a, 1), None);
    index_pages(entries, reused, None);
    index_pages(entries, last, None);
    arena = Pages::new();

    let mut live = [PageRange::default(); 91];
    let mut seed = 82265u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..24_000 {
        let i = (next() % 91) as usize;
        let range = &mut live[i];
        if range.first != 0 {
            index_pages(entries, *range, None);
            assert_eq!(find(entries, &buffers, range.first * 4096, 1), None);
            assert_eq!(find(entries, &buffers, range.end * 4096 - 1, 1), None);
            arena.give(*range);
            *range = PageRange::default();
        } else {
            let size = 1 + next() % (3 * 65536);
            *range = arena.take(size.div_ceil(4096));
            assert_ne!(range.first, 0);
            let base = range.first * 4096;
            assert_eq!(find(entries, &buffers, base, 1), None);
            buffers[i] = Some((base, size));
            index_pages(entries, *range, Some(i as u16));
            assert_eq!(find(entries, &buffers, base, size), Some(i));
            assert_eq!(find(entries, &buffers, base, size + 1), None);
        }
        for (j, range) in live.iter().enumerate() {
            if range.first == 0 {
                continue;
            }
            let (base, size) = buffers[j].unwrap();
            let end = base + size;
            assert_eq!(find(entries, &buffers, end - 1, 1), Some(j));
            assert_eq!(find(entries, &buffers, end - 1, 2), None);
        }
    }
}

#[test]
fn displays() {
    use Mapping::{Invalid, Map, Reuse};
    use core::cell::Cell;

    // The mock page and two independent slots from gpu_host_test.cpp at
    // 36682034. Only a new mapping invokes the native physical allocator.
    let calls = Cell::new(0);
    let mut front = DisplayMapping::default();
    let mut back = DisplayMapping::default();
    let mut out = ScreenBuffer::default();
    let resolve =
        |slot: &mut DisplayMapping, base, size, expected: Mapping, out: &mut ScreenBuffer| {
            let action = mapping(
                base,
                size,
                slot.physical,
                slot.buffer.handle,
                slot.buffer.aligned_size,
            );
            assert_eq!(action as u8, expected as u8);
            let mapped = if matches!(action, Map) {
                calls.set(calls.get() + 1);
                (base != 9).then_some(ScreenBuffer {
                    handle: calls.get(),
                    gpu_va: 0xffff_e000,
                    aligned_size: (size + 4095) & !4095,
                })
            } else {
                None
            };
            if !action.resolve(base, mapped, |replacement| *slot = replacement) {
                return false;
            }
            *out = slot.buffer;
            true
        };
    assert!(!resolve(&mut front, 0, 1, Invalid, &mut out));
    assert!(!resolve(&mut front, 1, 0, Invalid, &mut out));
    assert_eq!(calls.get(), 0);
    assert!(resolve(&mut front, 1, 12, Map, &mut out));
    assert_eq!((out.handle, out.aligned_size), (1, 4096));
    assert!(resolve(&mut front, 1, 4096, Reuse, &mut out));
    assert_eq!(calls.get(), 1);
    assert!(resolve(&mut back, 2, 4097, Map, &mut out));
    assert_eq!(calls.get(), 2);
    assert_eq!(
        (back.buffer.gpu_va, back.buffer.aligned_size),
        (0xffff_e000, 8192)
    );
    assert!(!resolve(&mut front, 9, 8, Map, &mut out));
    assert_eq!((out.handle, front.buffer.handle), (2, 1));
    assert!(resolve(&mut front, 1, 8, Reuse, &mut out));
    assert_eq!((calls.get(), out.handle), (3, 1));
    assert!(resolve(&mut front, 1, 4097, Map, &mut out));
    assert_eq!(front.buffer.handle, 4);
    assert!(resolve(&mut front, 3, 8, Map, &mut out));
    assert_eq!((front.buffer.handle, back.buffer.handle), (5, 2));

    const {
        assert!(needs_conversion(0x5247_6841)); // RGhA
        assert!(!needs_conversion(0x4247_5241)); // BGRA
        assert!(!needs_conversion(0));
    }
    assert!(!conversion(63, 256, 16, 4));
    assert!(!conversion(64, 255, 16, 4));
    assert!(conversion(64, 256, 16, 4));
    assert!(!conversion(64, 256, u32::MAX, u32::MAX));

    let surfaces = [0u32; 2];
    let a = core::ptr::from_ref(&surfaces[0]).cast();
    let b = core::ptr::from_ref(&surfaces[1]).cast();
    let buffer = |used, source, owner, pitch, size| Conversion {
        source,
        owner,
        size,
        pitch,
        used,
    };
    let mut slots = [
        buffer(false, a, 7, 64, 256),
        buffer(true, b, 7, 64, 256),
        buffer(true, a, 8, 64, 256),
        buffer(true, a, 7, 63, 256),
        buffer(true, a, 7, 64, 255),
        buffer(true, a, 7, 64, 256),
    ];
    let find = |slots: &[Conversion], source, width, height| {
        find_conversion(slots.len() as u32, source, 7, width, height, |slot| {
            slots[slot as usize]
        })
    };
    assert_eq!(find(&slots[..5], a, 16, 4), None);
    assert_eq!(find(&slots, a, 16, 4), Some(5));
    assert_eq!(find(&slots, b, 16, 4), Some(1));
    assert_eq!(find(&slots, a, u32::MAX, u32::MAX), None);
    slots[0].used = true;
    assert_eq!(find(&slots, a, 16, 4), Some(0));
    slots[0].source = b;
    assert_eq!(find(&slots, a, 16, 4), Some(5));
}

#[test]
fn jobs() {
    // PectinClBatch and PectinQueuedTfu wire sizes from drivers/gpu/jobs.h.
    const BATCH: usize = 180;
    const QUEUED: usize = 312;
    assert!(!submit_valid(false, BATCH, BATCH, false, false));
    assert!(!submit_valid(true, BATCH - 1, BATCH, false, false));
    assert!(submit_valid(true, BATCH, BATCH, false, false));
    assert!(submit_valid(true, BATCH, BATCH, false, true));
    assert!(!submit_valid(true, QUEUED - 1, QUEUED, true, true));
    assert!(!submit_valid(true, QUEUED + 1, QUEUED, true, false));
    assert!(submit_valid(true, QUEUED + 1, QUEUED, true, true));

    // V2Result values and their independent IOReturn codes.
    assert_eq!(completion(2) as u32, 0xe000_02e2);
    assert_eq!(completion(3) as u32, 0xe000_02d5);
    assert_eq!(completion(4) as u32, 0xe000_02d8);
    assert_eq!(completion(1) as u32, 0xe000_02c2);
    assert_eq!(completion(0), 0);
    super::jobs::replies();
}
