//! The V3D address space uses 4 KiB pages and 64 KiB reservations.
#![forbid(unsafe_code)]

const UNIT: u64 = 4096;
const GROUP: u32 = 16;
const BASE: u32 = 0x0100_0000 >> 12;
const PHYSICAL_LIMIT: u64 = 1 << 36;
const EXTENT: u64 = 1 << 32;
const STRIDE: u64 = GROUP as u64 * UNIT;
pub const TOKENS: usize = (EXTENT / STRIDE) as usize;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct PageRange {
    pub first: u32,
    pub end: u32,
}

impl PageRange {
    fn count(self) -> u32 {
        self.end.wrapping_sub(self.first)
    }
}

#[repr(C)]
pub struct Arena {
    pub used: u32,
    pub frontier: u32,
    pub lost: u32,
}

impl Arena {
    // Fill a vacancy with the last hole. First-fit order is visible to clients.
    fn erase(&mut self, holes: &mut [PageRange], index: usize) {
        if let Some(&last) = holes.last()
            && let Some(hole) = holes.get_mut(index)
        {
            *hole = last;
            self.used -= 1;
        }
    }

    pub fn take(&mut self, holes: &mut [PageRange], pages: u32, limit: u32) -> PageRange {
        if pages == 0 || pages >= limit.saturating_sub(BASE) {
            return PageRange::default();
        }
        let size = (pages + GROUP - 1) & !(GROUP - 1);
        for (index, hole) in holes.iter_mut().enumerate() {
            if hole.count() < size {
                continue;
            }
            let first = hole.first;
            hole.first += size;
            if hole.first == hole.end {
                self.erase(holes, index);
            }
            return PageRange {
                first,
                end: first + size,
            };
        }
        // The frontier must remain strictly below the high-water limit.
        if size >= limit.saturating_sub(self.frontier) {
            return PageRange::default();
        }
        let first = self.frontier;
        self.frontier += size;
        PageRange {
            first,
            end: self.frontier,
        }
    }

    // Return a new hole for the caller to initialize in spare storage, if any.
    pub fn give(
        &mut self,
        holes: &mut [PageRange],
        mut range: PageRange,
        capacity: u32,
    ) -> Option<PageRange> {
        if range.first < BASE || range.first >= range.end || range.end > self.frontier {
            return None;
        }
        // Each swap can move the other neighbour to an earlier slot.
        while let Some(active) = holes.get_mut(..self.used as usize) {
            let Some(index) = active.iter().position(|hole| {
                if hole.end == range.first {
                    range.first = hole.first;
                } else if hole.first == range.end {
                    range.end = hole.end;
                } else {
                    return false;
                }
                true
            }) else {
                break;
            };
            self.erase(active, index);
        }
        if range.end == self.frontier {
            self.frontier = range.first;
        } else if self.used < capacity {
            self.used += 1;
            return Some(range);
        } else {
            self.lost = self.lost.wrapping_add(range.count());
        }
        None
    }
}

#[repr(C)]
pub struct PhysicalRun {
    pub address: u64,
    pub bytes: u64,
}

// Destruction and a failed installation both clear the highest entry first.
pub fn clear(first: u32, count: u32, mut write: impl FnMut(u32, u32)) {
    for offset in (0..count).rev() {
        write(first.wrapping_add(offset), 0);
    }
}

// The native allocator includes one extra page backed by read-only scratch.
// Publish the guard only after all descriptor runs have been installed.
pub fn install(
    reservation: PageRange,
    length: u64,
    scratch: u64,
    next: impl FnMut(u64) -> PhysicalRun,
    mut write: impl FnMut(u32, u32),
) -> bool {
    let pages = length.div_ceil(UNIT);
    if pages >= u64::from(reservation.count()) || !populate(reservation, length, next, &mut write) {
        return false;
    }
    write(
        reservation.first + pages as u32,
        0x1000_0000 | (scratch / UNIT) as u32,
    );
    true
}

// Emit consecutive writable entries per run. If a run is invalid, undo
// exactly the entries already installed.
pub fn populate(
    reservation: PageRange,
    length: u64,
    mut next: impl FnMut(u64) -> PhysicalRun,
    mut write: impl FnMut(u32, u32),
) -> bool {
    if length == 0
        || reservation.first >= reservation.end
        || length > u64::from(reservation.count()) * UNIT
    {
        return false;
    }
    let mut offset = 0;
    let mut expected = 0;
    let mut written = 0;
    while offset < length {
        let run = next(offset);
        let bytes = run.bytes.min(length - offset);
        let within = offset % UNIT;
        let aligned = if within == 0 {
            run.address.is_multiple_of(UNIT)
        } else {
            run.address == expected
        };
        if bytes == 0
            || run.address == 0
            || run.address >= PHYSICAL_LIMIT
            || bytes > PHYSICAL_LIMIT - run.address
            || !aligned
        {
            clear(reservation.first, written, write);
            return false;
        }
        // A page split across two contiguous descriptor runs needs one entry.
        let delta = if within == 0 { 0 } else { UNIT - within };
        if delta < bytes {
            let count = (bytes - delta).div_ceil(UNIT) as u32;
            let frame = ((run.address + delta) / UNIT) as u32;
            for i in 0..count {
                write(reservation.first + written + i, (0x3000_0000 | frame) + i);
            }
            written += count;
        }
        offset += bytes;
        expected = run.address + bytes;
    }
    true
}

#[repr(C)]
pub struct Bounds {
    pub size: u64,
    pub base: u32,
    pub used: bool,
}

// Every reservation starts on a 64 KiB group boundary. Record a one-based
// slot in each group, or zero on retirement before the arena reuses it.
pub fn index_pages(entries: &mut [u16; TOKENS], range: PageRange, slot: Option<u16>) {
    let first = (range.first / GROUP) as usize;
    let end = (range.end / GROUP) as usize;
    if let Some(groups) = entries.get_mut(first..end) {
        groups.fill(slot.map_or(0, |slot| slot.wrapping_add(1)));
    }
}

// The index names one candidate. Its reservation can outlast the useful byte
// range. A contained span still needs a separate ownership check.
pub fn resolve(
    entries: &[u16; TOKENS],
    slots: u32,
    address: u64,
    bytes: u64,
    bounds: impl FnOnce(u16) -> Bounds,
) -> Option<u16> {
    if !(UNIT..EXTENT).contains(&address) || bytes == 0 || bytes > EXTENT - address {
        return None;
    }
    let token = entries[(address / STRIDE) as usize];
    if token == 0 || u32::from(token) > slots {
        return None;
    }
    let slot = token - 1;
    let buffer = bounds(slot);
    let base = u64::from(buffer.base);
    (buffer.used
        && address >= base
        && bytes <= buffer.size
        && address - base <= buffer.size - bytes)
        .then_some(slot)
}

#[repr(C)]
pub struct BufferUse {
    pub users: u8,
    pub released: bool,
}

impl BufferUse {
    pub fn pin(&mut self) -> bool {
        let Some(count) = self.users.checked_add(1) else {
            return false;
        };
        self.users = count;
        true
    }

    pub fn unpin(&mut self) -> bool {
        self.users = self.users.saturating_sub(1);
        self.released && self.users == 0
    }

    pub fn release(&mut self) -> bool {
        self.released = true;
        self.users == 0
    }
}
