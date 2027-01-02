//! Workgroup reference traversal from tests/graphics/coarsen_reference.inc
//! at 7f3d61e7. Classify the original Mesa tags and sources directly.
#[cfg(native_coarsen_test)]
pub(super) mod flow;
#[cfg(native_coarsen_test)]
pub(super) mod transform;

use super::{Def, Read, Site};
use core::ffi::CStr;

pub(super) fn uniform<'a>(read: &Read<'a>, value: Def<'a>, depth: u32) -> bool {
    if depth > 16 {
        return false;
    }
    let instr = read.producer(value);
    // SAFETY: The producer remains linked in this immutable graph. Mesa
    // provides a static intrinsic name for the lifetime of its operations.
    let fields = unsafe { (read.0.instruction)(instr) };
    match fields.ty {
        5 | 7 => true,
        4 => {
            assert!(!fields.name.is_null());
            // SAFETY: The instruction is a linked intrinsic with the
            // static NUL-terminated name from nir_intrinsic_infos.
            match unsafe { CStr::from_ptr(fields.name) }.to_bytes() {
                b"load_workgroup_id" | b"load_num_workgroups" | b"load_workgroup_size" => true,
                b"load_ubo" => {
                    let operands = read.operands(Site::instruction(instr));
                    uniform(read, operands[0].def, depth + 1)
                        && uniform(read, operands[1].def, depth + 1)
                }
                _ => false,
            }
        }
        0 => {
            for source in read.operands(Site::instruction(instr)) {
                if !uniform(read, source.def, depth + 1) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}
