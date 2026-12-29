//! OpenCL work-item and image queries, workgroup events and vector shuffles.

use crate::nir::{
    Builder, Def, MAX_COMPONENTS,
    texture::{Call, Lookup},
};

// Checked against air2nir.h by the caller in air2nir.c.
const RANGE: i32 = 0;
const IMAGES: i32 = 2;

pub(crate) enum Error {
    Other,
    MissingDimension,
    InvalidTexture,
}

pub(crate) fn query<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    buffer_mask: &mut u32,
) -> Result<Option<Def<'a>>, Error> {
    // Only the buffers supplied by Apple's OpenCL count as kernel bindings.
    // Their offset precedes the buffer index in the original instruction stream.
    let mut words = |buffer: i32, width, offset: u32| {
        let offset = b.imm_int(offset as i32);
        *buffer_mask |= 1 << buffer;
        b.load_ubo32(width, b.imm_int(buffer), offset, 4)
    };
    let name = call.inst.callee_name();
    let (vector, size) = match name {
        b"air.get_null_wg_event" => return Ok(Some(b.imm_int(0))),
        b"air.wait_wg_events" => {
            b.barrier(crate::nir::simd::Barrier::Workgroup);
            return Ok(None);
        }
        b"air.get_work_dim.i32" => return Ok(Some(words(RANGE, 1, 12))),
        b"air.get_global_id.i32" | b"air.get_global_offset.i32" => {
            let offset = words(RANGE, 3, 0);
            let value = if name == b"air.get_global_id.i32" {
                b.iadd(b.global_invocation_id(), offset)
            } else {
                offset
            };
            (value, false)
        }
        b"air.get_local_id.i32" => (b.local_invocation_id(), false),
        b"air.get_group_id.i32" => (b.workgroup_id(), false),
        b"air.get_global_size.i32" => (super::compute::grid_size(b), true),
        b"air.get_local_size.i32" => (b.workgroup_size(), true),
        b"air.get_num_groups.i32" => (b.num_workgroups(), true),
        _ => {
            let order = name.starts_with(b"air.get_channel_order_");
            if !order && !name.starts_with(b"air.get_channel_data_type_") {
                return Err(Error::Other);
            }
            let slot = match call.count {
                0 => None,
                _ => call.resource(0).and_then(|resource| resource.texture()),
            }
            .filter(|&slot| slot != u32::MAX)
            .ok_or(Error::InvalidTexture)?;
            // Each image's channel type is followed by its channel order.
            let offset = slot.wrapping_mul(8) + if order { 4 } else { 0 };
            return Ok(Some(words(IMAGES, 1, offset)));
        }
    };

    // Resolve the dimension after loading the vector, even for malformed calls.
    if call.count != 1 {
        return Err(Error::MissingDimension);
    }
    let dimension = call
        .arg(0)
        .and_then(|arg| call.resolve_or_undef(arg))
        .ok_or(Error::MissingDimension)?;
    // Dimensions past Z return one for sizes and counts, zero for IDs and offsets.
    Ok(Some(b.opencl_component(vector, dimension, size)))
}

pub(crate) fn shuffle<'a>(
    b: Builder<'a>,
    first: Def<'a>,
    second: Option<Def<'a>>,
    mask: Def<'a>,
) -> Option<Def<'a>> {
    // Both values selected by bcsel must have the same bit width.
    if second.is_some_and(|other| first.bits() != other.bits()) {
        return None;
    }
    // A three-component input occupies four lanes for mask arithmetic.
    // The next bit above the lane index selects the second input.
    let width = match first.components() {
        3 => 4,
        n => u64::from(n),
    };
    let mut lanes = [first; MAX_COMPONENTS];
    let result = &mut lanes[..mask.components() as usize];
    for (i, lane) in result.iter_mut().enumerate() {
        let selector = b.u2u32(b.channel(mask, i as u32));
        let index = b.iand_imm(selector, width - 1);
        *lane = b.vector_extract(first, index);
        if let Some(second) = second {
            let use_second = b.ine_imm(b.iand_imm(selector, width), 0);
            *lane = b.bcsel(use_second, b.vector_extract(second, index), *lane);
        }
    }
    Some(b.vector(result))
}
