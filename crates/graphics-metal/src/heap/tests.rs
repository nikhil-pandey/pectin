//! WindowServer heap memory reuse from tests/graphics/test_heap_cache.c at 0b0f89f6.
use super::{Action, Cache, ENTRIES, Memory, Texture};

const PAGE: u64 = 16_384;
const LIMIT: u64 = 64 * PAGE;

fn empty() -> Cache {
    Cache {
        entries: [Memory::default(); ENTRIES],
        count: 0,
        bytes: 0,
        used: 0,
        peak: 0,
        last: 0,
    }
}

fn request(bytes: u64) -> Texture {
    Texture {
        bytes,
        width: 1,
        height: 1,
        format: 1,
        levels: 1,
    }
}

// The native caller frees one allocation at a time and retries.
fn keep(cache: &mut Cache, memory: Memory, size: u64) -> (usize, bool) {
    let mut freed = 0;
    loop {
        match cache.keep(size, memory).0 {
            Action::Reject => return (freed, false),
            Action::Keep => return (freed, true),
            Action::Evict => freed += 1,
        }
    }
}

#[test]
fn allocation_rounding() {
    for need in (1..(40_u64 << 20)).step_by(4099) {
        let bytes = request(need).allocation();
        assert!(bytes >= need);
        assert!(bytes.is_multiple_of(PAGE));
        assert!(bytes - need < (need / 4).max(PAGE));
        assert_eq!(request(bytes).allocation(), bytes);
    }
}

#[test]
fn mapping_and_cache_state_return_once() {
    let mut cache = empty();
    let mut memory = Memory {
        bytes: 4 * PAGE,
        map: 0x2000,
        handle: 7,
        address: 0x1000,
        cpu_dirty: 1,
        ..Memory::default()
    };
    assert!(!cache.take(&request(PAGE)).0);
    assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
    assert_eq!(cache.bytes, memory.bytes);
    let (found, got) = cache.take(&request(4 * PAGE));
    assert!(found);
    assert_eq!(got.handle, 7);
    assert_eq!(got.address, 0x1000);
    assert_eq!(got.map, 0x2000);
    assert_eq!(got.bytes, 4 * PAGE);
    assert_eq!(got.cpu_dirty, 1);
    assert_eq!(got.needs_cpu_sync, 0);
    assert_eq!((cache.count, cache.bytes), (0, 0));
    assert!(!cache.take(&request(4 * PAGE)).0);

    assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
    assert!(!cache.take(&request(4 * PAGE + 1)).0);
    assert!(!cache.take(&request(PAGE)).0);
    let (found, got) = cache.take(&request(4 * PAGE - 100));
    assert!(found && got.handle == 7);

    // Smallest fit, then oldest among equals.
    for (i, pages) in [6, 5, 5, 4].into_iter().enumerate() {
        memory.handle = i as u32 + 1;
        memory.bytes = pages * PAGE;
        assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
    }
    for handle in [2, 3, 1] {
        let (found, got) = cache.take(&request(5 * PAGE - 1));
        assert!(found);
        assert_eq!(got.handle, handle);
    }
    assert_eq!(cache.count, 1);
    assert_eq!(cache.entries[0].handle, 4);
    assert_eq!(cache.bytes, 4 * PAGE);
}

#[test]
fn resizing_surface() {
    let mut cache = empty();
    let mut fresh = 0;
    for i in 0..200 {
        let need = (700 + i % 40) * 4 * (450 + i % 30);
        let (found, memory) = cache.take(&request(need));
        fresh += usize::from(!found);
        assert!(memory.bytes >= need);
        assert!(keep(&mut cache, memory, 8 << 20).1);
    }
    assert!(fresh <= 3);
}

#[test]
fn byte_and_entry_limits() {
    let mut cache = empty();
    let mut memory = Memory {
        bytes: PAGE,
        map: 0x2000,
        address: 0x1000,
        cpu_dirty: 1,
        ..Memory::default()
    };
    for handle in 1..=2 {
        memory.handle = handle;
        assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
    }
    memory.bytes = LIMIT + PAGE;
    assert_eq!(keep(&mut cache, memory, LIMIT), (0, false));
    assert_eq!(cache.count, 2);
    memory.bytes = LIMIT;
    assert_eq!(keep(&mut cache, memory, LIMIT), (2, true));
    assert_eq!((cache.count, cache.bytes), (1, LIMIT));

    cache = empty();
    memory.bytes = PAGE;
    for i in 0..ENTRIES {
        memory.handle = i as u32;
        assert_eq!(keep(&mut cache, memory, u64::MAX), (0, true));
    }
    memory.handle = 99;
    assert_eq!(keep(&mut cache, memory, u64::MAX), (1, true));
    assert_eq!(cache.count as usize, ENTRIES);
    assert_eq!(cache.entries[0].handle, 1);
    assert_eq!(cache.entries[ENTRIES - 1].handle, 99);
    assert_eq!(cache.bytes, ENTRIES as u64 * PAGE);
}

#[test]
fn peak_frame_exceeds_heap_size() {
    let mut cache = empty();
    let mut fresh = 0;
    for _ in 0..5 {
        let mut used = [Memory::default(); 14];
        for (i, item) in used.iter_mut().enumerate() {
            let pages = if i % 3 == 0 { 20 } else { 80 };
            let need = pages * PAGE;
            let (found, memory) = cache.take(&request(need));
            fresh += usize::from(!found);
            *item = memory;
            cache.acquire(memory.bytes, memory.handle);
        }
        for memory in used {
            cache.used -= memory.bytes;
            assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
            assert!(cache.used + cache.bytes <= cache.peak);
        }
    }
    assert_eq!(fresh, 14);
    assert_eq!(cache.used, 0);
    assert!(cache.peak > LIMIT);
    assert_eq!(cache.limit(LIMIT), cache.peak);
}

#[test]
fn overlapping_frames_keep_their_handles() {
    const SHAPES: [usize; 8] = [24, 20, 24, 90, 24, 20, 128, 24];
    let mut cache = empty();
    let mut frames = [[Memory::default(); SHAPES.len()]; 2];
    let mut previous = [[0; SHAPES.len()]; 2];
    let mut next = 1;
    let mut moved = 0;
    for frame in 0..12 {
        let index = frame % 2;
        for (i, width) in SHAPES.into_iter().enumerate() {
            let texture = Texture {
                bytes: PAGE,
                width,
                height: 20,
                format: 80,
                levels: 1,
            };
            let before = cache.last;
            let (found, mut memory) = cache.take(&texture);
            if !found {
                memory.handle = next;
                next += 1;
            }
            memory.width = width as u32;
            memory.height = 20;
            memory.format = 80;
            memory.before = before;
            cache.last = memory.handle;
            if frame >= 4 && memory.handle != previous[index][i] {
                moved += 1;
            }
            previous[index][i] = memory.handle;
            frames[index][i] = memory;
        }
        if frame > 0 {
            for memory in frames[1 - index] {
                assert_eq!(keep(&mut cache, memory, LIMIT), (0, true));
            }
        }
    }
    assert_eq!(next as usize, 2 * SHAPES.len() + 1);
    assert_eq!(moved, 0);
}
