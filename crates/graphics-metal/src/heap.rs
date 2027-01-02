//! Automatic heap ranges and retained WindowServer textures from
//! graphics/metal/{device.m,heap_cache.h} at cb2c523.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

const ALIGN: usize = 256;
pub(crate) const ENTRIES: usize = 256;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub offset: usize,
    pub length: usize,
}

#[repr(C)]
pub(crate) struct Size {
    pub bytes: usize,
    pub alignment: usize,
}

pub(crate) fn buffer_size(length: usize) -> Size {
    Size {
        bytes: length.wrapping_add(ALIGN - 1) & !(ALIGN - 1),
        alignment: ALIGN,
    }
}

pub(crate) fn texture_size(width: usize, height: usize) -> Size {
    let pitch = width.max(1).wrapping_mul(4).wrapping_add(63) & !63;
    let bytes = pitch.wrapping_mul(height.max(1));
    Size {
        bytes: if bytes == 0 { 4096 } else { bytes },
        alignment: 64,
    }
}

// First fitting gap in offset order. The size query also needs the largest
// aligned gap, including the tail beyond the final allocation.
fn gaps(
    spans: &[Span],
    size: usize,
    length: usize,
    alignment: usize,
) -> (Option<(usize, usize)>, usize) {
    let mut first = None;
    let mut largest = 0;
    let mut position = 0_usize;
    for index in 0..=spans.len() {
        let aligned = position.wrapping_add(alignment - 1) / alignment * alignment;
        let end = spans.get(index).map_or(size, |span| span.offset);
        if let Some(free) = end.checked_sub(aligned) {
            largest = largest.max(free);
            if first.is_none() && free >= length {
                first = Some((index, aligned));
            }
        }
        if let Some(span) = spans.get(index) {
            position = span.offset.wrapping_add(span.length);
        }
    }
    (first, largest)
}

pub(crate) fn available(spans: &[Span], size: usize, alignment: usize) -> usize {
    gaps(spans, size, 1, alignment.max(ALIGN)).1 & !(ALIGN - 1)
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Buffer {
    pub offset: usize,
    pub length: usize,
    pub address: u32,
    pub valid: bool,
}

pub(crate) fn reserve(
    spans: &[Span],
    size: usize,
    base: u32,
    length: usize,
    placed: bool,
    offset: usize,
) -> (Buffer, Option<(usize, Span)>) {
    // Placement checks the requested length, even for zero. The returned
    // buffer and automatic allocation both use the four-byte minimum.
    let bytes = if length == 0 { 4 } else { length };
    let (offset, insertion) = if placed {
        if offset > size || length > size - offset {
            return (Buffer::default(), None);
        }
        (offset, None)
    } else {
        let length = buffer_size(bytes).bytes;
        let Some((index, offset)) = gaps(spans, size, length, ALIGN).0 else {
            return (Buffer::default(), None);
        };
        (offset, Some((index, Span { offset, length })))
    };
    (
        Buffer {
            offset,
            length: bytes,
            address: base.wrapping_add(offset as u32),
            valid: true,
        },
        insertion,
    )
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Memory {
    pub bytes: u64,
    pub map: u64,
    pub handle: u32,
    pub address: u32,
    pub cpu_dirty: u8,
    pub needs_cpu_sync: u8,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub generation: u64,
    pub before: u32,
}

#[repr(C)]
pub(crate) struct Cache {
    pub entries: [Memory; ENTRIES],
    pub count: u32,
    pub bytes: u64,
    pub used: u64,
    pub peak: u64,
    pub last: u32,
}

#[repr(C)]
pub(crate) struct Texture {
    pub bytes: u64,
    pub width: usize,
    pub height: usize,
    pub format: usize,
    pub levels: usize,
}

#[repr(u32)]
pub(crate) enum Action {
    Reject,
    Keep,
    Evict,
}

impl Texture {
    fn allocation(&self) -> u64 {
        // Four steps per power of two, with a minimum step of one 16 KiB page.
        let mut step = 16_384_u64;
        while step * 8 < self.bytes {
            step *= 2;
        }
        self.bytes.div_ceil(step) * step
    }

    fn same_shape(&self, memory: &Memory) -> bool {
        memory.width == self.width as u32
            && memory.height == self.height as u32
            && memory.format == self.format as u32
    }
}

impl Cache {
    pub(crate) fn acquire(&mut self, bytes: u64, handle: u32) -> u32 {
        self.used = self.used.wrapping_add(bytes);
        self.peak = self.peak.max(self.used);
        core::mem::replace(&mut self.last, handle)
    }

    fn remove(&mut self, index: usize) -> Memory {
        let memory = self.entries[index];
        self.entries
            .copy_within(index + 1..self.count as usize, index);
        self.count -= 1;
        self.bytes = self.bytes.wrapping_sub(memory.bytes);
        memory
    }

    // A frame tends to request the same shapes in order. Prefer the shape
    // that followed the previous handle, then the oldest matching shape.
    // Otherwise take the smallest suitable allocation, oldest first on ties.
    fn select(&self, texture: &Texture, most: u64) -> Option<usize> {
        let active = &self.entries[..self.count as usize];
        let fits = |m: &Memory| m.bytes >= texture.bytes && m.bytes <= most;
        let mut same = None;
        for (index, memory) in active.iter().enumerate() {
            if fits(memory) && texture.same_shape(memory) {
                if memory.before == self.last {
                    return Some(index);
                }
                same.get_or_insert(index);
            }
        }
        same.or_else(|| {
            active
                .iter()
                .enumerate()
                .filter(|(_, m)| fits(m))
                .min_by_key(|(_, m)| m.bytes)
                .map(|(index, _)| index)
        })
    }

    // A miss reports the size the native allocator must request.
    fn take(&mut self, texture: &Texture) -> (bool, Memory) {
        let bytes = texture.allocation();
        let Some(index) = self.select(texture, bytes + texture.bytes / 2) else {
            return (
                false,
                Memory {
                    bytes,
                    ..Memory::default()
                },
            );
        };
        (true, self.remove(index))
    }

    pub(crate) fn reuse(&mut self, texture: Texture) -> (bool, Memory) {
        let (found, mut memory) = self.take(&texture);
        if !found {
            return (false, memory);
        }
        memory.before = self.acquire(memory.bytes, memory.handle);
        // Only a matching single-level texture inherits the old picture.
        if memory.width as usize != texture.width
            || memory.height as usize != texture.height
            || memory.format as usize != texture.format
            || texture.levels != 1
        {
            memory.generation = 0;
        }
        (true, memory)
    }

    fn limit(&self, size: u64) -> u64 {
        self.peak.max(size).saturating_sub(self.used)
    }

    // Return at most one eviction. The caller must unlock to submit work
    // and free that allocation, then check the current budget again.
    pub(crate) fn keep(&mut self, size: u64, memory: Memory) -> (Action, Option<Memory>) {
        let limit = self.limit(size);
        if memory.bytes > limit {
            return (Action::Reject, None);
        }
        let bytes = self.bytes.wrapping_add(memory.bytes);
        if self.count as usize == ENTRIES || bytes > limit {
            if self.count == 0 {
                return (Action::Reject, None);
            }
            return (Action::Evict, Some(self.remove(0)));
        }
        self.entries[self.count as usize] = memory;
        self.count += 1;
        self.bytes = bytes;
        (Action::Keep, None)
    }

    pub(crate) fn drain(&mut self) -> &[Memory] {
        let count = self.count;
        self.count = 0;
        self.bytes = 0;
        self.peak = self.used;
        &self.entries[..count as usize]
    }
}
