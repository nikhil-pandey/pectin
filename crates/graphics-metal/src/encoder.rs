//! Metal argument, vertex and texture binding decisions from graphics/metal at fb64a6e.
#![forbid(unsafe_code)]

use crate::encoder_ffi::reflection::{Array, Member, Structure};

// Fixed records use a size_t overflow sentinel. Reflected argument buffers
// and their nested arrays have native NSUInteger arithmetic, including wrap.
pub(crate) fn argument_offset(
    base: usize,
    element: usize,
    stride: usize,
    reflected: bool,
) -> usize {
    if reflected {
        base.wrapping_add(element.wrapping_mul(stride))
    } else {
        base.saturating_add(element.saturating_mul(stride))
    }
}

// Reflected ids can be sparse. The final id occupied by a nested member,
// rather than the number of members, determines the next array element.
impl Structure<'_> {
    fn ids(self) -> usize {
        let mut ids = 1;
        for member in self.members() {
            let width = if let Some(structure) = member.structure() {
                structure.ids()
            } else {
                member.array().map_or(1, Array::ids)
            };
            ids = ids.max(member.index().wrapping_add(width));
        }
        ids
    }

    fn field_offset(self, mut index: usize) -> Option<usize> {
        let mut structure = self;
        let mut offset = 0usize;
        loop {
            // The last member wins when several have the same starting id.
            let mut selected: Option<Member<'_>> = None;
            for member in structure.members() {
                if member.index() <= index
                    && selected.is_none_or(|previous| member.index() >= previous.index())
                {
                    selected = Some(member);
                }
            }
            let member = selected?;
            index = index.wrapping_sub(member.index());
            offset = offset.wrapping_add(member.offset());
            let mut child = member.structure();
            let mut array = member.array();
            while let Some(current) = array {
                let ids = current.element_ids();
                let length = current.length();
                let element = index.checked_div(ids)?;
                if element >= length {
                    return None;
                }
                index %= ids;
                // Metal reports no stride for resource arrays.
                let stride = match current.stride() {
                    0 => size_of::<u64>(),
                    stride => stride,
                };
                offset = argument_offset(offset, element, stride, true);
                child = current.element_structure();
                array = current.element_array();
            }
            let Some(next) = child else {
                return (index == 0).then_some(offset);
            };
            structure = next;
        }
    }
}

impl Array<'_> {
    fn element_ids(self) -> usize {
        if let Some(structure) = self.element_structure() {
            structure.ids()
        } else {
            self.element_array().map_or(1, Self::ids)
        }
    }

    fn ids(self) -> usize {
        self.length().wrapping_mul(self.element_ids())
    }
}

pub(crate) fn argument_field(
    structure: Option<Structure<'_>>,
    length: usize,
    base: usize,
    index: usize,
    size: usize,
) -> Record {
    if let Some(structure) = structure {
        let field = structure.field_offset(index).unwrap_or(usize::MAX);
        record(length, base, field, 1, size)
    } else {
        // Fixed encoders reserve a full word even for constantDataAtIndex:.
        record(length, base, index, size_of::<u64>(), size_of::<u64>())
    }
}

// Keep the validity flag separate. A zero-byte field can begin at the end
// of the buffer. Argument slots and vertices always require a full record.
#[repr(C)]
pub(crate) struct Record {
    pub offset: usize,
    pub valid: bool,
}

pub(crate) fn record(
    length: usize,
    base: usize,
    index: usize,
    stride: usize,
    bytes: usize,
) -> Record {
    let offset = index
        .checked_mul(stride)
        .and_then(|relative| base.checked_add(relative));
    if let Some(offset) = offset
        && stride != 0
        && offset <= length
        && bytes <= length - offset
    {
        return Record {
            offset,
            valid: true,
        };
    }
    Record {
        offset: 0,
        valid: false,
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Sampler {
    pub normalized: u8,
    pub min_linear: u8,
    pub mag_linear: u8,
    pub mip: u8,
    pub addr_s: u8,
    pub addr_t: u8,
    pub addr_r: u8,
    pub border: u8,
    pub compare: u8,
    pub aniso: u8,
    pub lod_min: f32,
    pub lod_max: f32,
}

#[repr(C)]
pub(crate) struct DecodedSampler {
    pub sampler: Sampler,
    pub valid: bool,
}

const SAMPLER_TAG: u64 = 0x534d;

// V3D clamps both LODs to 12 bits with eight fractional bits. The original
// comparison maps NaN to zero and rounds positive halfway values up.
fn lod(value: f32) -> u64 {
    if value >= 4095.0 / 256.0 {
        4095
    } else if value > 0.0 {
        (value * 256.0 + 0.5) as u64
    } else {
        0
    }
}

impl Sampler {
    pub(crate) fn id(&self) -> u64 {
        SAMPLER_TAG << 48
            | u64::from(self.normalized & 1)
            | u64::from(self.min_linear & 1) << 1
            | u64::from(self.mag_linear & 1) << 2
            | u64::from(self.mip & 3) << 3
            | u64::from(self.addr_s & 7) << 5
            | u64::from(self.addr_t & 7) << 8
            | u64::from(self.addr_r & 7) << 11
            | u64::from(self.border & 3) << 14
            | u64::from(self.compare & 7) << 16
            | u64::from(self.aniso & 31) << 19
            | lod(self.lod_min) << 24
            | lod(self.lod_max) << 36
    }

    pub(crate) fn decode(id: u64) -> DecodedSampler {
        if id >> 48 != SAMPLER_TAG {
            return DecodedSampler {
                sampler: Self::default(),
                valid: false,
            };
        }
        DecodedSampler {
            valid: true,
            sampler: Self {
                normalized: (id & 1) as u8,
                min_linear: (id >> 1 & 1) as u8,
                mag_linear: (id >> 2 & 1) as u8,
                mip: (id >> 3 & 3) as u8,
                addr_s: (id >> 5 & 7) as u8,
                addr_t: (id >> 8 & 7) as u8,
                addr_r: (id >> 11 & 7) as u8,
                border: (id >> 14 & 3) as u8,
                compare: (id >> 16 & 7) as u8,
                aniso: (id >> 19 & 31) as u8,
                lod_min: (id >> 24 & 4095) as f32 / 256.0,
                lod_max: (id >> 36 & 4095) as f32 / 256.0,
            },
        }
    }
}

// The native table increments its counter under the texture lock. Slot zero
// aliases slot one, generation zero aliases one, and the first number is two.
pub(crate) fn texture_id(issued: u32) -> u64 {
    let number = issued.wrapping_add(1);
    let slot = (number & 0xfff).max(1);
    let generation = (number >> 12).max(1);
    0x5241_5659_0000_0000 | u64::from((generation << 12) | slot)
}

pub(crate) fn texture_count(first: usize, count: usize, limit: usize) -> usize {
    count.min(limit.saturating_sub(first))
}

#[repr(C)]
#[derive(Default, PartialEq)]
pub(crate) struct Geometry {
    pub kind: u32,
    pub stride: u32,
    pub color_offset: u32,
    pub packed: bool,
}

pub(crate) fn geometry(kind: u8, packed: bool) -> Geometry {
    // VertexShaderConfig byte 2 selects surface, line or point records.
    let (stride, color_offset, packed) = match kind {
        0 => (48, 32, packed),
        1 => (if packed { 12 } else { 16 }, 8, packed),
        2 => (16, 12, true),
        _ => return Geometry::default(),
    };
    Geometry {
        kind: u32::from(kind),
        stride,
        color_offset,
        packed,
    }
}

#[repr(u8)]
pub(crate) enum InlineCopy {
    Empty,
    Local,
    Reuse,
    Grow,
}

pub(crate) fn inline_copy(length: usize, capacity: usize, local: usize) -> InlineCopy {
    if length == 0 || length > u32::MAX as usize {
        InlineCopy::Empty
    } else if length <= local {
        InlineCopy::Local
    } else if length <= capacity {
        InlineCopy::Reuse
    } else {
        InlineCopy::Grow
    }
}
