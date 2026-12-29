//! GPU job validation and scanout reuse.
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
pub enum Mapping {
    Invalid,
    Reuse,
    Map,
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
