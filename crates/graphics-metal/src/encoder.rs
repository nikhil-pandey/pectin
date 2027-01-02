//! Metal argument, vertex and texture binding decisions from graphics/metal at fb64a6e.
#![forbid(unsafe_code)]

use crate::encoder_ffi::reflection::{Array, Member, Structure};
use core::ffi::c_void;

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
            let (bytes, mut child, mut array) = member.field();
            offset = offset.wrapping_add(bytes);
            while let Some(current) = array {
                let ids = current.element_ids();
                let length = current.length();
                let element = index.checked_div(ids)?;
                if element >= length {
                    return None;
                }
                index %= ids;
                // Metal reports no stride for resource arrays.
                let (stride, structure, nested) = current.element();
                let stride = match stride {
                    0 => size_of::<u64>(),
                    stride => stride,
                };
                offset = argument_offset(offset, element, stride, true);
                child = structure;
                array = nested;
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

// Resource offsets add to a mapped buffer's NSUInteger binding offset
// before the bounds check. Inline arguments always start at zero.
pub(crate) fn resource_word(length: usize, binding: usize, field: u32) -> Option<usize> {
    let offset = binding.wrapping_add(field as usize);
    let word = record(length, offset, 0, 1, size_of::<u64>());
    word.valid.then_some(word.offset)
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

// mfcs_sampler in graphics/compiler/mfcs.h.
#[repr(C)]
#[derive(Default)]
pub(crate) struct SamplerBinding {
    pub valid: u8,
    pub min_linear: u8,
    pub mag_linear: u8,
    pub addr_s: u8,
    pub addr_t: u8,
    pub normalized: u8,
    pub border: u8,
    pub mip: u8,
    pub addr_r: u8,
    pub compare: u8,
    pub lod_clamp: u8,
    pub max_aniso: u8,
    pub lod_min: f32,
    pub lod_max: f32,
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

    pub(crate) fn bind(self, clamps: Option<(f32, f32)>) -> SamplerBinding {
        // The encoder replaces both LOD clamps together. Only argument-buffer
        // samplers pass through the resource ID's fixed-point representation.
        let (lod_min, lod_max) = clamps.unwrap_or((self.lod_min, self.lod_max));
        SamplerBinding {
            valid: 1,
            min_linear: self.min_linear,
            mag_linear: self.mag_linear,
            addr_s: self.addr_s,
            addr_t: self.addr_t,
            normalized: self.normalized,
            border: self.border,
            mip: self.mip,
            addr_r: self.addr_r,
            compare: self.compare,
            lod_clamp: 1,
            max_aniso: self.aniso,
            lod_min,
            lod_max,
        }
    }

    pub(crate) fn argument(id: u64) -> SamplerBinding {
        if id >> 48 != SAMPLER_TAG {
            return SamplerBinding::default();
        }
        Self {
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
        }
        .bind(None)
    }
}

const TEXTURE_TAG: u64 = 0x5241_5659;

// The device holds its texture lock during each operation. Slot zero
// aliases slot one, generation zero aliases one, and the first number is two.
fn texture_id(issued: u32) -> u64 {
    let number = issued.wrapping_add(1);
    let slot = (number & 0xfff).max(1);
    let generation = (number >> 12).max(1);
    (TEXTURE_TAG << 32) | u64::from((generation << 12) | slot)
}

// Entries are non-owning. Only the native caller may retain or dereference a texture.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct TextureEntry {
    pub id: u64,
    pub object: *mut c_void,
}

#[repr(C)]
pub(crate) struct TextureTable {
    pub issued: u32,
    pub slots: [TextureEntry; 4096],
}

impl TextureTable {
    pub(crate) fn candidate(id: u64) -> bool {
        id >> 32 == TEXTURE_TAG && Self::slot(id) != 0
    }

    pub(crate) fn slot(id: u64) -> usize {
        (id & 0xfff) as usize
    }

    pub(crate) fn publish(&mut self, object: *mut c_void) -> u64 {
        self.issued = self.issued.wrapping_add(1);
        let id = texture_id(self.issued);
        self.slots[Self::slot(id)] = TextureEntry { id, object };
        id
    }

    pub(crate) fn find(&self, id: u64) -> *mut c_void {
        let entry = &self.slots[Self::slot(id)];
        if entry.id == id {
            entry.object
        } else {
            core::ptr::null_mut()
        }
    }

    pub(crate) fn retire(&mut self, id: u64, object: *const c_void) {
        let entry = &mut self.slots[Self::slot(id)];
        // Slot zero aliases slot one. A newer texture can have the same ID.
        if core::ptr::eq(entry.object, object) {
            *entry = TextureEntry::default();
        }
    }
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

pub(crate) enum InlineCopy {
    Empty,
    Local,
    Large,
}

// Only WindowServer rejects copies that would narrow the binding length.
// Application render and compute store the entire NSUInteger byte count.
pub(crate) fn inline_copy(length: usize, local: usize) -> InlineCopy {
    if length == 0 || length > u32::MAX as usize {
        InlineCopy::Empty
    } else if length <= local {
        InlineCopy::Local
    } else {
        InlineCopy::Large
    }
}

// The samplers() cases in tests/graphics/test_arguments.c now exercise the
// decoder through the same binding used for indirect shader resources.
#[test]
fn samplers() {
    let s = Sampler {
        normalized: 1,
        min_linear: 1,
        mag_linear: 0,
        mip: 2,
        addr_s: 5,
        addr_t: 4,
        addr_r: 3,
        border: 2,
        compare: 7,
        aniso: 16,
        lod_min: 1.5,
        lod_max: 1e9,
    };
    let t = Sampler::argument(s.id());
    assert_eq!(t.valid, 1);
    assert!(
        t.normalized == 1
            && t.min_linear == 1
            && t.mag_linear == 0
            && t.mip == 2
            && t.addr_s == 5
            && t.addr_t == 4
    );
    assert!(t.addr_r == 3 && t.border == 2 && t.compare == 7 && t.max_aniso == 16);
    assert!(t.lod_min == 1.5 && t.lod_max == 4095.0 / 256.0);
    assert!(Sampler::argument(0).valid == 0 && Sampler::argument(1).valid == 0);
    assert_eq!(Sampler::argument(0x5241_5659_0000_0000 | 4097).valid, 0);
}
