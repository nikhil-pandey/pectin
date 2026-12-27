//! OpenCL builders and the translator's operand lookup in air_lower.h.

use super::{
    Builder, Def,
    texture::{Call, Lookup},
};
use crate::air2nir::opencl::{self, Error};
use crate::llvm::Value;
use core::ffi::c_void;
use core::mem::{offset_of, size_of};

builders! {
    "pectin_nir_math_";
    global_invocation_id() -> Def;
    local_invocation_id() -> Def;
    num_workgroups() -> Def;
    opencl_component(vector: Def<'a>, dimension: Def<'a>, size: bool) -> Def if
        vector.components() == 3 && vector.bits() == 32;
    load_ubo32(width: u32, slot: Def<'a>, offset: Def<'a>, alignment: u32) -> Def if
        matches!(width, 1 | 3) && matches!(alignment, 4 | 16) &&
        slot.components() == 1 && slot.bits() == 32 && offset.components() == 1 && offset.bits() == 32;
}

#[derive(Default)]
#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    buffer_mask: u32,
    handled: bool,
    invalid_texture: bool,
}

const _: () = {
    assert!(size_of::<ResultSlot>() == 16 && align_of::<ResultSlot>() == 8);
    assert!(offset_of!(ResultSlot, buffer_mask) == 8 && offset_of!(ResultSlot, handled) == 12);
    assert!(offset_of!(ResultSlot, invalid_texture) == 13);
};

/// # Safety
/// Supply an exclusive builder, a live immutable LLVM call with its argument
/// count and a synchronous mf_air_texture_lookup bound to this shader. A plain
/// dimension lookup returns a shader-owned definition or null. Resource
/// lookups supply the argument kind and slot.
// SAFETY: Sole definition of mf_air_opencl_query in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_opencl_query<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    count: u32,
    data: *mut c_void,
    lookup: Lookup<'a>,
) -> ResultSlot {
    let mut out = ResultSlot::default();
    let Some(inst) = value.instruction() else {
        return out;
    };
    let mut call = Call {
        data,
        lookup,
        inst,
        count,
        fragment: false,
        int64: false,
    };
    match opencl::query(b, &mut call, &mut out.buffer_mask) {
        Ok(value) => out.value = value.0,
        Err(Error::Other) => return out,
        Err(Error::MissingDimension) => {}
        Err(Error::InvalidTexture) => out.invalid_texture = true,
    }
    out.handled = true;
    out
}

/// # Safety
/// Supply an exclusive builder and live definitions from its shader with
/// valid NIR component counts. The second input may be null. When present
/// its elements must have the same bit width as the first input's.
// SAFETY: Sole definition of mf_air_opencl_shuffle in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_opencl_shuffle<'a>(
    b: Builder<'a>,
    first: Def<'a>,
    second: Def<'a>,
    mask: Def<'a>,
) -> Def<'a> {
    let second = (!second.0.is_null()).then_some(second);
    opencl::shuffle(b, first, second, mask)
}
