//! GPU job validation and scanout reuse.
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
