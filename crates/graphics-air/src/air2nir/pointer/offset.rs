//! AIR byte offsets and argument-buffer texture and sampler assignments.

use super::{SSBO, UBO, lower::Address};
use crate::llvm::{Value, ir::gep::Index};
use crate::nir::{
    Builder, Def,
    offset::{Scalar, Term},
};

pub(crate) fn gep<'a>(
    b: Builder<'a>,
    indices: impl Iterator<Item = Option<Index<'a>>>,
    mut lookup: impl FnMut(Value<'a>) -> Option<(Def<'a>, bool)>,
) -> (Def<'a>, bool) {
    let mut offset = b.imm_int(0);
    for index in indices {
        let Some(index) = index else {
            return (offset, false);
        };
        match index {
            Index::Field(bytes) => offset = b.iadd_imm(offset, bytes as i64),
            Index::Element(index, stride) => {
                // Immediate indices are signed. The 32-bit address consumes
                // the low product even when a large stride overflows i64.
                if let Some(index) = index.integer() {
                    offset = b.iadd_imm(offset, index.wrapping_mul(stride as i64));
                } else {
                    let Some((value, failed)) = lookup(index) else {
                        break;
                    };
                    offset = b.iadd(offset, b.imul_imm(b.u2u32(value), stride as i64));
                    // getd can supply an undefined value with a diagnostic.
                    if failed {
                        break;
                    }
                }
            }
        }
    }
    (offset, true)
}

fn constant_offset(scalar: Scalar<'_>) -> Option<u32> {
    match scalar.term()? {
        Term::Constant(value) => Some(value),
        Term::Add(x, y) => Some(constant_offset(x)?.wrapping_add(constant_offset(y)?)),
    }
}

// mf_air_info.arg_resources in air2nir.h. Both resource classes share
// the record table but have separate masks for the low 16 slots.
#[repr(C)]
pub(crate) struct Resource {
    offset: u32,
    buffer: u8,
    slot: u8,
    sampler: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Resource>() == 8 && align_of::<Resource>() == 4);
    assert!(offset_of!(Resource, offset) == 0 && offset_of!(Resource, buffer) == 4);
    assert!(offset_of!(Resource, slot) == 5 && offset_of!(Resource, sampler) == 6);
};

impl crate::nir::interface::Info {
    /// Byte offset, argument buffer, assigned slot and sampler flag.
    pub fn argument_resource(&self, index: u32) -> Option<(u32, u8, u8, bool)> {
        let used = self.arg_resources.get(..self.arg_resource_count as usize)?;
        let resource = used.get(index as usize)?;
        Some((
            resource.offset,
            resource.buffer,
            resource.slot,
            resource.sampler,
        ))
    }
}

pub(crate) enum ResourceError {
    NotFixed,
    Full,
}

pub(crate) fn resource_slot(
    address: Address<'_>,
    sampler: bool,
    records: &mut [Resource; 32],
    count: &mut u32,
    mask: &mut u32,
) -> Result<u32, ResourceError> {
    let root = address.root;
    if !matches!(root.kind, UBO | SSBO) || root.candidates != 0 || root.resource >= 31 {
        return Err(ResourceError::NotFixed);
    }
    let buffer = root.resource as u8;
    let offset = constant_offset(Scalar::first(
        address.offset.ok_or(ResourceError::NotFixed)?,
    ))
    .ok_or(ResourceError::NotFixed)?;
    let used = records.get(..*count as usize).ok_or(ResourceError::Full)?;
    if let Some(record) = used
        .iter()
        .rev()
        .find(|r| r.sampler == sampler && r.buffer == buffer && r.offset == offset)
    {
        return Ok(u32::from(record.slot));
    }
    let slot = mask.trailing_ones();
    if slot >= 16 {
        return Err(ResourceError::Full);
    }
    let record = records
        .get_mut(*count as usize)
        .ok_or(ResourceError::Full)?;
    // The disk cache copies the full eight bytes. Preserve the zeroed
    // trailing byte from translation setup instead of copying struct padding.
    record.offset = offset;
    record.buffer = buffer;
    record.slot = slot as u8;
    record.sampler = sampler;
    *mask |= 1 << slot;
    *count += 1;
    Ok(slot)
}
