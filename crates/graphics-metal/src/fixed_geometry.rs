//! Fixed geometry staging from graphics/metal/renderer/geometry.h at ae766158.
//! Fixed pipeline layouts retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use crate::fixed_draw::{Allocation, Layout, Stream};
use crate::math_ffi::affine;
use core::mem::MaybeUninit;

pub(crate) const DEPENDENCIES: usize = 28;
const MESH_BYTES: usize = Layout::MESH.stride as usize;
const COMPACT_BYTES: usize = Layout::MESH.offsets[3] as usize;

pub(crate) fn reference(handles: &mut [u32; DEPENDENCIES], count: u32, handle: u32) -> u32 {
    let used = count as usize;
    if handle == 0 || used >= handles.len() || handles[..used].contains(&handle) {
        return count;
    }
    handles[used] = handle;
    count + 1
}

impl Stream {
    pub fn vertices(&mut self, count: usize, stride: usize) -> Allocation {
        // Consume 16-byte alignment before testing capacity. Vertex storage
        // checks the full allocation size and advances the 32-bit cursor
        // with the low word of the payload length.
        let block = self.allocate(16, 0);
        if !block.valid || stride == 0 {
            return Allocation::default();
        }
        let available = self.size.min(isize::MAX as u64) - u64::from(block.start);
        if count > available as usize / stride {
            return Allocation::default();
        }
        self.used = self.used.wrapping_add((count * stride) as u32);
        block
    }
}

#[repr(C)]
pub(crate) struct Quad {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub rgba: [f32; 4],
}

pub(crate) type QuadVertices = [[f32; 8]; 6];

impl Quad {
    pub fn vertices(self, width: usize, height: usize) -> QuadVertices {
        let x = [self.x, self.x + self.width].map(|v| affine(-1.0, 2.0, v / width as f32));
        let y = [self.y, self.y + self.height].map(|v| affine(1.0, -2.0, v / height as f32));
        let [r, g, b, a] = self.rgba;
        [0, 1, 3, 0, 3, 2].map(|corner: usize| {
            let right = corner & 1;
            let bottom = corner >> 1;
            let u = [self.u0, self.u1][right];
            let v = [self.v0, self.v1][bottom];
            [x[right], y[bottom], u, v, r, g, b, a]
        })
    }
}

// graphics/metal/encoder/mesh.h at 736a5f36 selects the vertex stride
// from the bound constant length. Preserve every byte supplied by the app,
// including unused words, until a shader selects initialized fields.
#[repr(C)]
pub(crate) struct MeshInput {
    pub constants: [MaybeUninit<u32>; 44],
    pub has_uv: bool,
}

impl MeshInput {
    pub fn compact(lighting: Option<[MaybeUninit<u32>; 20]>) -> Self {
        let mut words = [MaybeUninit::new(0); 44];
        for index in [0, 5, 10, 15] {
            words[index].write(1.0_f32.to_bits());
            words[index + 16].write(1.0_f32.to_bits());
        }
        words[38].write(5.0_f32.to_bits());
        words[39].write(0.45_f32.to_bits());
        if let Some(lighting) = lighting {
            words[..16].copy_from_slice(&lighting[..16]);
            words[32..36].copy_from_slice(&lighting[16..]);
        } else {
            words[33].write(1.0_f32.to_bits());
            words[35].write(0.25_f32.to_bits());
        }
        Self {
            constants: words,
            has_uv: false,
        }
    }
}

#[repr(u32)]
pub(crate) enum Stage {
    Staged,
    NoSpace,
    Invalid,
}

#[derive(Clone, Copy)]
pub(crate) struct Mesh {
    pub first: usize,
    pub count: usize,
    pub index_width: u32,
    pub with_uv: bool,
}

impl Mesh {
    pub fn stage(
        self,
        stream: &mut Stream,
        transfer: impl FnOnce(Allocation, usize) -> Stage,
    ) -> Stage {
        if !matches!(self.index_width, 0 | 2 | 4) {
            return Stage::Invalid;
        }
        let saved = stream.used;
        let block = stream.vertices(self.count, MESH_BYTES);
        if !block.valid {
            return Stage::NoSpace;
        }
        let result = transfer(block, self.count * MESH_BYTES);
        if matches!(result, Stage::Invalid) {
            // A bad source rolls back even the padding. Bytes from earlier
            // successful elements are left in the unused part of the stream.
            stream.used = saved;
        }
        result
    }

    // Copy the bytes verbatim. GPU vertex fields need not all be initialized
    // by the caller. Only selected indices and the new UV words are scalars.
    pub fn copy(
        self,
        vertices: &[MaybeUninit<u8>],
        output: &mut [MaybeUninit<u8>],
        index: impl Fn(usize) -> Option<usize>,
    ) -> Option<()> {
        if output.len() != self.count.checked_mul(MESH_BYTES)? {
            return None;
        }
        let stride = if self.with_uv {
            MESH_BYTES
        } else {
            COMPACT_BYTES
        };
        let available = vertices.len() / stride;
        if self.with_uv && self.index_width == 0 {
            // Even a zero-count bulk copy checks the first input record.
            if self.first >= available || self.count > available - self.first {
                return None;
            }
            let start = self.first * stride;
            output.copy_from_slice(&vertices[start..start + self.count * stride]);
            return Some(());
        }
        let (records, _) = output.as_chunks_mut::<MESH_BYTES>();
        for (i, vertex) in records.iter_mut().enumerate() {
            // The original encoder checks first + i even for indexed draws.
            let sequential = self.first.checked_add(i)?;
            let source = if self.index_width == 0 {
                sequential
            } else {
                index(i)?
            };
            if source >= available {
                return None;
            }
            let start = source * stride;
            vertex[..stride].copy_from_slice(&vertices[start..start + stride]);
            vertex[stride..].fill(MaybeUninit::new(0));
        }
        Some(())
    }
}

pub(crate) struct MeshDraw {
    pub limit: u32,
    pub valid: bool,
    pub textured: bool,
}

pub(crate) fn mesh_draw(address: u32, first: u32, count: u32, texture: u32) -> MeshDraw {
    MeshDraw {
        limit: first.wrapping_add(count),
        valid: address != 0 && count >= 3,
        textured: texture != 0,
    }
}
