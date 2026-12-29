//! Type and use analysis before lowering AIR to NIR.

use crate::llvm::{
    Value,
    ir::{Scalar, Type, linkage, opcode},
};
use core::ffi::CStr;

pub(crate) struct Shape {
    pub bits: u32,
    pub is_float: bool,
}

impl Shape {
    pub(crate) fn supported(&self) -> bool {
        matches!(self.bits, 1 | 8 | 16 | 32 | 64)
    }
}

// Most i64 values are indices widened for 64-bit pointers. V3D addresses
// use 32 bits. Keep the upper half only when the function depends on it.
pub(crate) fn shape(scalar: Scalar, int64: bool) -> Option<Shape> {
    let bits = match scalar {
        Scalar::Half => 16,
        Scalar::Float => 32,
        Scalar::Integer(64) if !int64 => 32,
        Scalar::Integer(bits) => bits,
        _ => return None,
    };
    Some(Shape {
        bits,
        is_float: matches!(scalar, Scalar::Half | Scalar::Float),
    })
}

// Bitcasts must also agree with the width in the original LLVM module.
pub(crate) fn raw_bits(ty: Type) -> u32 {
    shape(ty.scalar, true).map_or(0, |s| ty.components.wrapping_mul(s.bits))
}

fn wide_call(name: &[u8]) -> bool {
    if name.starts_with(b"llvm.lifetime.") || name.starts_with(b"air.is_uniform.") {
        return false;
    }
    // OpenCL passes an i64 index or count even for narrow elements.
    let index = name.starts_with(b"air.vload")
        || name.starts_with(b"air.vstore")
        || name.starts_with(b"air.async_wg_");
    !index || name.windows(3).any(|s| s == b"i64")
}

pub(crate) fn uses_int64(function: Value<'_>) -> bool {
    use opcode::*;
    function.instructions().any(|inst| {
        let wide = Scalar::Integer(64);
        if inst.value().scalar() != wide && !inst.operands().any(|v| v.scalar() == wide) {
            return false;
        }
        // Adding, multiplying, masking and truncating only need the low
        // halves. Comparisons alone are loop counters of 32-bit indices.
        match inst.opcode() {
            LSHR | ASHR | UDIV | SDIV | UREM | SREM | UI_TO_FP | SI_TO_FP | FP_TO_UI | FP_TO_SI
            | BITCAST | LOAD | STORE => true,
            CALL => wide_call(inst.callee_name()),
            _ => false,
        }
    })
}

// Vertex shaders that write to device memory need SSBOs for device buffers.
pub(crate) fn stores_device_memory(function: Value<'_>) -> bool {
    function.instructions().any(|inst| {
        let index = match inst.opcode() {
            opcode::STORE => 1,
            _ if inst.is_memory_intrinsic() => 0,
            _ => return false,
        };
        inst.operands()
            .nth(index)
            .is_some_and(|dest| dest.scalar() == Scalar::Pointer(1))
    })
}

// Only globals with an initializer reach this test.
pub(crate) fn global_is_fixed_table(
    constant: bool,
    externally_initialized: bool,
    linkage: u32,
) -> bool {
    use linkage::*;
    constant
        && !externally_initialized
        && matches!(
            linkage,
            INTERNAL | PRIVATE | EXTERNAL | LINK_ONCE_ODR | WEAK_ODR
        )
}

// A one-ulp low estimate can turn a tie into a strict win. Correct roots
// compared directly or through a single add/subtract (a distance bias).
pub(crate) fn sqrt_feeds_compare(root: Value<'_>) -> bool {
    root.instruction_users().any(|user| match user.opcode() {
        opcode::FCMP => true,
        opcode::FADD | opcode::FSUB => user
            .value()
            .instruction_users()
            .any(|next| next.opcode() == opcode::FCMP),
        _ => false,
    })
}

// AIR represents argument-buffer textures and samplers as pointers. Only
// the consuming calls distinguish these resources from plain addresses.
pub(crate) fn opaque_use(pointer: Value<'_>, depth: u32) -> Option<&'static CStr> {
    for user in pointer.instruction_users() {
        match user.opcode() {
            opcode::CALL => {
                let name = user.callee_name();
                if name.starts_with(b"air.")
                    && (name.windows(7).any(|s| s == b"texture")
                        || name.windows(5).any(|s| s == b"depth"))
                {
                    return Some(if pointer.scalar() == Scalar::Pointer(2) {
                        c"sampler"
                    } else {
                        c"texture"
                    });
                }
            }
            opcode::PHI | opcode::SELECT | opcode::BITCAST | opcode::FREEZE if depth < 8 => {
                if let Some(resource) = opaque_use(user.value(), depth + 1) {
                    return Some(resource);
                }
            }
            _ => {}
        }
    }
    None
}
