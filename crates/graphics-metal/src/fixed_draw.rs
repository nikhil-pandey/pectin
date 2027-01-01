//! Fixed shader draws from graphics/metal/renderer/draw.h at 1082000a.
//! The fixed pipeline layouts retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

// The C adapter checks these offsets against the actual vertex structs.
#[repr(C)]
pub(crate) struct Layout {
    pub stride: u8,
    pub count: u8,
    pub offsets: [u8; 4],
    pub components: [u8; 4],
}

impl Layout {
    pub const QUAD: Self = Self {
        stride: 32,
        count: 3,
        offsets: [0, 8, 16, 0],
        components: [2, 2, 4, 0],
    };
    pub const MESH: Self = Self {
        stride: 48,
        count: 4,
        offsets: [0, 12, 24, 40],
        components: [3, 3, 4, 2],
    };
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Allocation {
    pub start: u32,
    pub address: u32,
    pub valid: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Stream {
    pub size: u64,
    pub base: u32,
    pub used: u32,
}

impl Stream {
    pub fn allocate(&mut self, alignment: u32, bytes: u32) -> Allocation {
        let mask = u64::from(alignment.wrapping_sub(1));
        let aligned = (u64::from(self.used) + mask) & !mask;
        let Ok(start) = u32::try_from(aligned) else {
            return Allocation::default();
        };
        // Alignment padding is consumed even when the payload will not fit.
        self.used = start;
        let Some(end) = start.checked_add(bytes) else {
            return Allocation::default();
        };
        if u64::from(end) > self.size {
            return Allocation::default();
        }
        self.used = end;
        Allocation {
            start,
            address: self.base.wrapping_add(start),
            valid: true,
        }
    }

    pub fn uniforms(&mut self, count: u16) -> Allocation {
        // QPU prefetch guard followed by one unwritten padding word.
        self.allocate(4, 4 * (u32::from(count) + 2))
    }

    pub fn state(&mut self, vertex: u32, layout: &Layout, uniforms: [u32; 3]) -> State {
        // Reserve the record only after all three uniform allocations have run.
        let record = if uniforms.contains(&0) {
            Allocation::default()
        } else {
            self.allocate(32, 32 + 16 * u32::from(layout.count))
        };
        State {
            record,
            uniforms,
            attributes: layout
                .offsets
                .map(|offset| vertex.wrapping_add(u32::from(offset))),
            // Four floats encode as zero in the V3D attribute record.
            vectors: layout.components.map(|components| components % 4),
        }
    }
}

#[repr(C)]
pub(crate) struct State {
    pub record: Allocation,
    pub uniforms: [u32; 3],
    pub attributes: [u32; 4],
    pub vectors: [u8; 4],
}

#[repr(C)]
pub(crate) struct Uniform {
    pub kind: u32,
    pub value: u32,
}

impl Uniform {
    // Persisted shader IDs in graphics/metal/shaders/bindings.h. Load an
    // inline constant only when the current program requests that word.
    pub fn word(
        &self,
        width: usize,
        height: usize,
        storage: &[u32; 3],
        constant: impl FnOnce() -> u32,
    ) -> u32 {
        match self.kind {
            2 => (64.0 * (width as f32 * 0.5)).to_bits(),
            3 => (64.0 * -(height as f32 * 0.5)).to_bits(),
            4 | 29 => 0, // Z offset and work group base
            5 => 1.0_f32.to_bits(),
            6 | 7 => storage[usize::from(self.kind == 7)] | (self.value & 0x00ff_ffff),
            19 => storage
                .get(self.value as usize)
                .copied()
                .unwrap_or_default(),
            37 => constant(),
            _ => self.value,
        }
    }
}

#[repr(C)]
pub(crate) struct Draw {
    pub used: usize,
    pub capacity: u32,
    pub pipeline: u32,
    pub pipelines: u32,
    pub count: u32,
    pub index: u32,
    pub index_width: u32,
    pub blend: i32,
    pub cull: bool,
    pub depth: bool,
    pub write_depth: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Packets {
    pub valid: bool,
    pub reverse: bool,
    pub write_depth: bool,
    pub compare: u8,
    pub blend: bool,
    pub source_factor: u8,
    pub index_type: u8,
}

impl Draw {
    pub fn packets(self) -> Packets {
        if self.pipeline >= self.pipelines || self.count < 3 {
            return Packets::default();
        }
        // A zero width selects VERTEX_ARRAY_PRIMS. An indexed draw must
        // have a buffer and use a supported V3D71 index type.
        let index_type = match self.index_width {
            0 => 0,
            2 if self.index != 0 => 1,
            4 if self.index != 0 => 2,
            _ => return Packets::default(),
        };
        if self.used.wrapping_add(256) > self.capacity as usize {
            return Packets::default();
        }
        Packets {
            valid: true,
            reverse: !self.cull,
            write_depth: self.write_depth,
            compare: if self.depth { 1 } else { 7 }, // LESS or ALWAYS
            blend: self.blend != 0,
            source_factor: if self.blend == 1 { 1 } else { 6 }, // ONE or SRC_ALPHA
            index_type,
        }
    }
}
