//! GPU job validation, queued cache maintenance and scanout reuse.
use crate::queue::MAX_BUFFERS;

#[repr(C)]
pub struct Commands {
    pub bin: u32,
    pub bin_end: u32,
    pub render: u32,
    pub render_end: u32,
    pub tiles: u32,
    pub bytes: u32,
    pub state: u32,
}

impl Commands {
    pub fn has_binning(&self) -> bool {
        self.bin != 0 && self.bin_end > self.bin
    }

    // Among mapped allocations, only dedicated tile buffers can skip the
    // second clean. Check both start addresses even for empty command lists.
    fn tile_scratch(&self, base: u32, bytes: u64) -> bool {
        if base == 0 || (base != self.tiles && base != self.state) {
            return false;
        }
        let start = u64::from(base);
        let span = start..start.wrapping_add(bytes);
        !span.contains(&u64::from(self.bin)) && !span.contains(&u64::from(self.render))
    }

    // Endpoints are exclusive. A render-only job needs no tile allocation.
    pub fn spans(&self, mut contains: impl FnMut(u32, u32) -> bool) -> bool {
        if self.bin > self.bin_end || self.render > self.render_end {
            return false;
        }
        if self.bin != self.bin_end {
            if !contains(self.bin, self.bin_end - self.bin)
                || (self.bytes != 0 && !contains(self.tiles, self.bytes))
            {
                return false;
            }
        } else if self.render == self.render_end {
            return false;
        }
        self.render == self.render_end || contains(self.render, self.render_end - self.render)
    }
}

// The worker lends its existing span array. Addresses are opaque mapping
// identities. The slot number is valid only while the BO lock is held.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SyncSpan {
    pub address: *mut core::ffi::c_void,
    pub bytes: u64,
    pub post_sync: bool,
    pub flags: u8,
    pub slot: u16,
    pub base: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct CachePlan {
    pub skipped_bytes: u64,
    pub skipped_syncs: u32,
    pub count: u32,
}

// The discriminant counts omitted operations from the normal pre/post pair.
#[derive(Clone, Copy, PartialEq)]
enum CacheSync {
    Both = 0,
    Before = 1,
    Skip = 2,
}

impl SyncSpan {
    fn cache_sync(self, commands: Option<&Commands>, d4: bool) -> CacheSync {
        const ALLOCATED: u8 = 1;
        const MAPPED: u8 = 2;
        const CLEANED: u8 = 4;
        if !d4 {
            return CacheSync::Both;
        }
        if self.flags & MAPPED == 0 {
            return CacheSync::Skip;
        }
        if self.flags & ALLOCATED == 0
            || !commands.is_some_and(|job| job.tile_scratch(self.base, self.bytes))
        {
            return CacheSync::Both;
        }
        if self.flags & CLEANED != 0 {
            CacheSync::Skip
        } else {
            CacheSync::Before
        }
    }
}

// Compact in submission order. Only retained spans suppress later aliases.
// Skipped entries still count each time, including repeated unmapped BOs.
pub fn cache_plan(spans: &mut [SyncSpan], commands: Option<&Commands>, d4: bool) -> CachePlan {
    let mut plan = CachePlan::default();
    for index in 0..spans.len() {
        let mut span = spans[index];
        let used = plan.count as usize;
        if span.address.is_null()
            || span.bytes == 0
            || spans
                .iter()
                .take(used)
                .any(|prior| prior.address == span.address)
        {
            continue;
        }
        let sync = span.cache_sync(commands, d4);
        plan.skipped_syncs += sync as u32;
        plan.skipped_bytes = plan
            .skipped_bytes
            .wrapping_add(span.bytes.wrapping_mul(sync as u64));
        if sync == CacheSync::Skip {
            continue;
        }
        span.post_sync = sync == CacheSync::Both;
        // One input contributes at most one output. The destination is
        // always at or before the current input, never in the unread suffix.
        if let Some(next) = spans.get_mut(used) {
            *next = span;
            plan.count += 1;
        }
    }
    plan
}

pub enum Job<'a> {
    Commands(&'a Commands),
    Transfer { input: u32, output: u32 },
    Compute { code: u32, uniforms: u32 },
}

pub struct Handles<'a> {
    pub entries: &'a mut [u32; MAX_BUFFERS as usize],
    pub count: &'a mut u32,
}

impl Handles<'_> {
    // Preserve every listed occurrence and its sync_bytes index. Deduplicate
    // implicit endpoints against the growing list, even when it is full.
    fn include(&mut self, handle: u32) -> bool {
        let count = *self.count as usize;
        let Some(listed) = self.entries.get(..count) else {
            return false;
        };
        if listed.contains(&handle) {
            return true;
        }
        let Some(next) = self.entries.get_mut(count) else {
            return false;
        };
        *next = handle;
        *self.count += 1;
        true
    }
}

impl Job<'_> {
    pub fn validate(
        self,
        mut resolve: impl FnMut(u32, u32, bool) -> Option<u32>,
        mut queued: Option<Handles<'_>>,
    ) -> bool {
        let display = matches!(self, Self::Transfer { .. });
        let mut endpoint = |address, bytes| {
            let Some(handle) = resolve(address, bytes, display) else {
                return false;
            };
            queued
                .as_mut()
                .is_none_or(|handles| handles.include(handle))
        };
        match self {
            Self::Commands(commands) => commands.spans(endpoint),
            Self::Transfer { input, output } => endpoint(input, 16) && endpoint(output, 16),
            Self::Compute { code, uniforms } => {
                endpoint(code & !7, 8) && (uniforms == 0 || endpoint(uniforms, 4))
            }
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum Mapping {
    Invalid,
    Reuse,
    Map,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ScreenBuffer {
    pub handle: u32,
    pub gpu_va: u32,
    pub aligned_size: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DisplayMapping {
    pub physical: u64,
    pub buffer: ScreenBuffer,
}

pub fn mapping(base: u64, bytes: u64, physical: u64, handle: u32, size: u64) -> Mapping {
    if base == 0 || bytes == 0 {
        Mapping::Invalid
    } else if handle == 0 || physical != base || bytes > size {
        Mapping::Map
    } else {
        Mapping::Reuse
    }
}

impl Mapping {
    // The native driver maps a new physical buffer between planning and
    // resolution. Leave the existing slot untouched on failure or reuse.
    pub fn resolve(
        self,
        base: u64,
        mapped: Option<ScreenBuffer>,
        publish: impl FnOnce(DisplayMapping),
    ) -> bool {
        match self {
            Self::Invalid => return false,
            Self::Reuse => {}
            Self::Map => {
                let Some(buffer) = mapped else { return false };
                publish(DisplayMapping {
                    physical: base,
                    buffer,
                });
            }
        }
        true
    }
}

pub fn conversion(pitch: u32, size: u64, width: u32, height: u32) -> bool {
    let stride = u64::from(pitch);
    stride >= u64::from(width) * 4 && stride * u64::from(height) <= size
}

pub fn submit_valid(input: bool, size: u64, required: u64, queued: bool, output: bool) -> bool {
    input && size >= required && (!queued || output)
}

// V2Result in v3d71_hw.hpp and IOReturn in kernel/runtime/darwin_abi.hpp.
pub fn completion(result: u32) -> i32 {
    let code: u32 = match result {
        0 => 0,
        2 => 0xe000_02e2, // Not permitted
        3 => 0xe000_02d5, // Busy
        4 => 0xe000_02d8, // Not ready
        _ => 0xe000_02c2, // Bad argument
    };
    code as i32
}
