//! Mesa builders for OpenCL queries.

use super::{Builder, Def};
use core::ffi::c_void;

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
