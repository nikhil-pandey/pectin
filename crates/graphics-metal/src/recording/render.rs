//! Direct application and WindowServer AIR draws in graphics/metal/device.m.
#![forbid(unsafe_code)]

use super::Buffer;

// FragmentShaderConfig excludes its tail padding (fragment_inputs.h).
// WindowServer already selected its start. Application draws consult
// fragment slot zero, preferring inline bytes over a mapped buffer.
pub(crate) fn fragment_config(
    binding: Option<&Buffer>,
    bytes: *const u8,
    length: usize,
) -> Option<(*const u8, usize)> {
    const SIZE: usize = 49;
    let (source, count) = match binding {
        None => (bytes, length.min(SIZE)),
        Some(slot) if !slot.bytes.is_null() => {
            (slot.bytes.cast(), (slot.bytes_len as usize).min(SIZE))
        }
        Some(slot) => {
            let offset = slot.offset as usize;
            let count = (slot.size as usize).min(SIZE);
            if bytes.is_null() || count > length.checked_sub(offset)? {
                return None;
            }
            (bytes.wrapping_add(offset), count)
        }
    };
    (!source.is_null() && count != 0).then_some((source, count))
}

#[repr(C)]
pub(crate) struct Area {
    pub width: u32,
    pub height: u32,
    pub viewport: [f64; 6],
    pub scissor: [u32; 4],
    pub has_scissor: u8,
    pub cull_mode: u8,
}

pub(crate) fn area(
    width: u32,
    height: u32,
    requested_width: usize,
    requested_height: usize,
    viewport: Option<&[f64; 6]>,
    scissor: Option<&[usize; 4]>,
    cull_back: bool,
) -> Area {
    // An attachment limits each dimension independently. A descriptor
    // supplies only the dimensions that the attachments left unspecified.
    let width = if width == 0 {
        requested_width as u32
    } else {
        width
    };
    let height = if height == 0 {
        requested_height as u32
    } else {
        height
    };
    Area {
        width,
        height,
        viewport: viewport
            .copied()
            .unwrap_or([0.0, 0.0, width.into(), height.into(), 0.0, 1.0]),
        scissor: scissor.map_or([0; 4], |rect| rect.map(|v| v as u32)),
        has_scissor: u8::from(scissor.is_some()),
        cull_mode: if cull_back { 2 } else { 0 },
    }
}

#[repr(C)]
pub(crate) struct Direct {
    pub primitive: usize,
    pub start: usize,
    pub count: usize,
    pub instances: usize,
    pub base_instance: usize,
    pub index_type: usize,
    pub base_vertex: isize,
    pub indexed: bool,
    pub window: bool,
}

// mfrp_draw in graphics/compiler/mfcs.h. Indexed application draws remain
// indexed even if no valid resource was supplied.
#[repr(C)]
pub(crate) struct Command {
    pub primitive: u8,
    pub vertex_start: u32,
    pub vertex_count: u32,
    pub instance_count: u32,
    pub base_instance: u32,
    pub indexed: u8,
    pub index_type: u8,
    pub index: Buffer,
    pub base_vertex: i32,
}

impl Direct {
    pub(crate) fn command(self, index: Buffer) -> Command {
        // Only WindowServer accepts a nonzero start for an indexed draw.
        // It recognizes UInt32 explicitly and treats every other type as UInt16.
        let index_type = if !self.indexed {
            0
        } else if self.window {
            u8::from(self.index_type == 1)
        } else {
            self.index_type as u8
        };
        Command {
            primitive: self.primitive as u8,
            vertex_start: if self.indexed && !self.window {
                0
            } else {
                self.start as u32
            },
            vertex_count: self.count as u32,
            instance_count: if self.window {
                1
            } else {
                self.instances as u32
            },
            base_instance: if self.window {
                0
            } else {
                self.base_instance as u32
            },
            indexed: u8::from(self.indexed),
            index_type,
            index,
            base_vertex: if self.indexed {
                self.base_vertex as i32
            } else {
                0
            },
        }
    }
}
