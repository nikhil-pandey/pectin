//! Original locked pool and cache policy from graphics/compiler/mfcs.c at
//! b9d1b4a. Buffer identities stand in for allocations in the removal trace.
use super::{BufferPool, CAPACITY, CopyMode, LEVELS, POOL_CAPACITY, Slot, Transfers};
mod views;

const POOL_LIMIT: u64 = 64 << 20;
const CACHE_LIMIT: u64 = 128 << 20;

struct Buffer {
    index: usize,
    size: u32,
    mapped: bool,
}

fn take(buffers: &[Buffer], bytes: u32, mapped: bool) -> Option<u32> {
    let mut selected = None;
    let mut best = u32::MAX;
    for buffer in buffers {
        if buffer.size < bytes || buffer.mapped != mapped {
            continue;
        }
        if buffer.size > bytes.wrapping_mul(2) && buffer.size > 256 << 10 {
            continue;
        }
        if buffer.size < best {
            best = buffer.size;
            selected = Some(buffer.index as u32);
            if best == bytes {
                break;
            }
        }
    }
    selected
}

fn give(pool: &BufferPool, buffers: &[Buffer], bytes: u32) {
    let plan = pool.give(bytes);
    if u64::from(bytes) > POOL_LIMIT / 2 {
        // The returned buffer itself was destroyed.
        assert_eq!(plan, None);
        return;
    }
    let mut retained: Vec<_> = buffers.iter().collect();
    let mut used: u64 = retained.iter().map(|b| u64::from(b.size)).sum();
    let mut destroyed = Vec::new();
    while retained.len() >= POOL_CAPACITY
        || (!retained.is_empty() && used + u64::from(bytes) > POOL_LIMIT)
    {
        let victim = retained.remove(0);
        assert!(destroyed.len() < POOL_CAPACITY);
        destroyed.push(victim.index);
        used -= u64::from(victim.size);
    }
    let returned = Buffer {
        index: buffers.len(),
        size: bytes,
        mapped: false,
    };
    retained.push(&returned);
    let count = plan.unwrap() as usize;
    assert_eq!(destroyed.len(), count);
    assert_eq!(retained.len(), buffers.len() - count + 1);
    for (index, &victim) in destroyed.iter().enumerate() {
        assert_eq!(victim, index);
    }
}

fn pool() -> usize {
    let sizes = [
        4096,
        8192,
        128 << 10,
        (128 << 10) + 1,
        256 << 10,
        (256 << 10) + 1,
        2 << 20,
        16 << 20,
        32 << 20,
        (32 << 20) + 1,
        1 << 31,
        u32::MAX,
    ];
    let mut cases = 0;
    for count in 0..=POOL_CAPACITY {
        for pattern in 0..8 {
            let mut pool = BufferPool {
                count: count as u32,
                ..BufferPool::default()
            };
            let mut buffers = Vec::with_capacity(count);
            for index in 0..count {
                let size = match pattern {
                    0 => 4096,
                    7 if index < 2 => 16 << 20,
                    _ => sizes[(index + pattern) % 7],
                };
                let mapped = (index + pattern).is_multiple_of(3);
                pool.size[index] = size;
                pool.mapped |= u32::from(mapped) << index;
                buffers.push(Buffer {
                    index,
                    size,
                    mapped,
                });
            }
            for bytes in sizes {
                for mapped in [false, true] {
                    assert_eq!(pool.take(bytes, mapped), take(&buffers, bytes, mapped));
                    cases += 1;
                }
                give(&pool, &buffers, bytes);
                cases += 1;
            }
        }
    }
    cases
}

struct Cache {
    entries: Vec<Slot>,
    used: u64,
    removed: Vec<u8>,
}

impl Cache {
    fn remove(&mut self, index: usize) {
        assert!(self.removed.len() < CAPACITY);
        let entry = self.entries.remove(index);
        self.removed.push(index as u8);
        self.used -= u64::from(entry.bytes);
    }

    fn invalidate(&mut self, handle: u32, surface: u32) {
        if handle == 0 && surface == 0 {
            return;
        }
        let mut index = 0;
        while let Some(entry) = self.entries.get(index) {
            if entry.handle == handle || (surface != 0 && entry.surface_id == surface) {
                self.remove(index);
            } else {
                index += 1;
            }
        }
    }

    fn evict(&mut self, need: u32, handle: u32, offset: u32) {
        let mut index = 0;
        while let Some(entry) = self.entries.get(index) {
            if entry.pins == 0 && entry.handle == handle && entry.offset == offset {
                self.remove(index);
            } else {
                index += 1;
            }
        }
        while self.entries.len() >= CAPACITY
            || (!self.entries.is_empty() && self.used + u64::from(need) > CACHE_LIMIT)
        {
            let mut best = u64::MAX;
            let mut victim = None;
            for (i, entry) in self.entries.iter().enumerate() {
                if entry.pins == 0 && entry.lru_tick < best {
                    victim = Some(i);
                    best = entry.lru_tick;
                }
            }
            let Some(victim) = victim else { break };
            self.remove(victim);
        }
    }
}

fn cache(count: u32, pattern: u32, need: u32, invalidate: bool) {
    let handle = pattern % 6;
    let surface = pattern % 5;
    let offset = pattern % 3;
    let mut slots = [Slot::default(); CAPACITY];
    let mut expected = Cache {
        entries: Vec::new(),
        used: 0,
        removed: Vec::new(),
    };
    for i in 0..count {
        let slot = Slot {
            handle: 1 + i % 4,
            surface_id: i % 7,
            offset: i % 3,
            lru_tick: if pattern == 0 {
                u64::MAX
            } else {
                u64::from((i * 7 + pattern) % 19)
            },
            pins: u32::from(pattern == 1 || (i + pattern).is_multiple_of(4)),
            bytes: (1 + i % 3) << 20,
        };
        expected.used += u64::from(slot.bytes);
        expected.entries.push(slot);
        slots[i as usize] = slot;
    }
    let active = &mut slots[..count as usize];
    let plan = if invalidate {
        expected.invalidate(handle, surface);
        super::invalidate(active, handle, surface)
    } else {
        expected.evict(need, handle, offset);
        super::evict(active, need, handle, offset)
    };
    assert_eq!(plan.indices(), expected.removed);
    let retained = expected.entries.len();
    assert_eq!(
        super::fits(retained as u32, expected.used, need),
        retained < CAPACITY && expected.used + u64::from(need) <= CACHE_LIMIT
    );
}

fn transfers() {
    for flags in 0..8 {
        let queue = flags & 1 != 0;
        let destination_clean = flags & 2 != 0;
        let source_clean = flags & 4 != 0;
        let mode = CopyMode::new(queue, destination_clean, source_clean);
        assert_eq!(mode.queued, queue && destination_clean);
        assert_eq!(mode.wait, !mode.queued || !source_clean);
    }
    for levels in 1..=LEVELS as u32 {
        for mask in 0..(1 << levels) {
            for clean in [false, true] {
                let plan = Transfers::plan(levels, mask, clean);
                assert_eq!(plan.chain, levels > 1);
                assert_eq!(plan.sync, levels > 1 && !clean);
                let mut count = 0;
                for level in 0..levels {
                    if levels == 1 || (mask & (1 << level)) != 0 {
                        assert_eq!(plan.levels[count], level as u8);
                        count += 1;
                    }
                }
                assert_eq!(usize::from(plan.count), count);
            }
        }
    }
}

#[test]
fn shadow_policy() {
    views::jobs();
    transfers();
    let pools = pool();
    let mut caches = 0;
    for need in [0, 1 << 20, 32 << 20, 64 << 20, (64 << 20) + 1, u32::MAX] {
        assert!(!super::cacheable(0, need));
        assert_eq!(
            super::cacheable(1, need),
            u64::from(need) <= CACHE_LIMIT / 2
        );
        for count in 0..=CAPACITY as u32 {
            for pattern in 0..32 {
                cache(count, pattern, need, need == 0);
                caches += 1;
            }
        }
    }
    let mut lookups = 0;
    let mut stores = 0;
    for levels in 1..=LEVELS {
        for level in 0..levels {
            for variant in 0..=20 {
                lookups += views::compare(levels, level, variant);
                stores += 1;
            }
        }
    }
    println!(
        "PASS {pools} buffer pool decisions, {caches} eviction and invalidation plans, {lookups} lookups, {stores} mip stores"
    );
}
