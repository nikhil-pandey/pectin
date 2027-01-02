//! The original LLVM queries from graphics/compiler/air2nir.c at 1298950.
use super::super::{
    Handle, Instruction, LLVMGetElementType, LLVMGetInitializer, LLVMGetIntTypeWidth,
    LLVMGetLinkage, LLVMGetPointerAddressSpace, LLVMGetTypeKind, LLVMGetVectorSize,
    LLVMIsExternallyInitialized, LLVMIsGlobalConstant, LLVMTypeOf, Value, linkage, opcode,
};
use crate::air2nir::analysis;
use core::ffi::CStr;

unsafe extern "C" {
    fn LLVMIsAFCmpInst(value: Handle) -> Handle;
    fn LLVMIsABinaryOperator(value: Handle) -> Handle;
    fn LLVMIsAStoreInst(value: Handle) -> Handle;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, index: u32) -> Handle;
}

// Read the type directly, independently of the translator's read_type.
struct Type {
    kind: u32,
    width: u32,
    bits: u32,
    address_space: u32,
}

impl Type {
    fn of(value: Value<'_>) -> Self {
        Self::read(value, false)
    }

    fn read(value: Value<'_>, texture: bool) -> Self {
        assert!(value.present());
        // SAFETY: The immutable module owns this value and every queried
        // type. Each type-specific query is guarded by its LLVMTypeKind.
        unsafe {
            let mut ty = LLVMTypeOf(value.0);
            if texture && LLVMGetTypeKind(ty) == 10 {
                assert_ne!(LLVMCountStructElementTypes(ty), 0);
                ty = LLVMStructGetTypeAtIndex(ty, 0);
            }
            let mut width = 1;
            if LLVMGetTypeKind(ty) == 13 {
                width = LLVMGetVectorSize(ty);
                ty = LLVMGetElementType(ty);
            }
            let kind = LLVMGetTypeKind(ty);
            let bits = match kind {
                1 => 16,
                2 => 32,
                8 => LLVMGetIntTypeWidth(ty),
                _ => 0,
            };
            let address_space = if kind == 12 {
                LLVMGetPointerAddressSpace(ty)
            } else {
                0
            };
            Self {
                kind,
                width,
                bits,
                address_space,
            }
        }
    }

    fn wide(&self) -> bool {
        self.kind == 8 && self.bits == 64
    }

    fn shape(&self, int64: bool) -> (bool, u32, u32, bool) {
        let (bits, float) = match self.kind {
            1 | 2 => (self.bits, true),
            8 if self.bits == 64 && !int64 => (32, false),
            8 => (self.bits, false),
            // For nonnumeric types the old output slots kept their sentinels.
            _ => return (false, self.width, 123, int64),
        };
        (
            matches!(bits, 1 | 8 | 16 | 32 | 64),
            self.width,
            bits,
            float,
        )
    }
}

// The original shape probe runs narrow, then wide, before each call.
pub(crate) fn wide_shape(value: Value<'_>) -> (bool, u32, u32, bool) {
    fixture_shape(value, true)
}

pub(crate) fn fixture_shape(value: Value<'_>, int64: bool) -> (bool, u32, u32, bool) {
    shape(Type::of(value), int64)
}

pub(crate) fn texture_shape(value: Value<'_>) -> (u32, u32, bool) {
    let (_, width, bits, float) = shape(Type::read(value, true), true);
    (width, bits, float)
}

fn shape(ty: Type, int64: bool) -> (bool, u32, u32, bool) {
    let (supported, width, bits, float) = ty.shape(int64);
    (
        supported,
        width,
        if matches!(ty.kind, 1 | 2 | 8) {
            bits
        } else {
            32
        },
        float,
    )
}

pub(super) fn compare_shape(value: Value<'_>) {
    let expected = Type::of(value);
    let actual = value.value_type().unwrap();
    assert_eq!(
        expected.width.wrapping_mul(expected.bits),
        analysis::raw_bits(actual)
    );
    for mode in [false, true] {
        let ty = value.value_type().unwrap();
        let shape = analysis::shape(ty.scalar, mode);
        let result = match shape {
            Some(s) => (s.supported(), ty.components, s.bits, s.is_float),
            None => (false, ty.components, 123, mode),
        };
        assert_eq!(expected.shape(mode), result);
    }
}

pub(super) fn compare_global(global: Value<'_>) {
    use linkage::*;
    // SAFETY: The module iterator supplies a live LLVM global variable.
    let fixed = unsafe {
        LLVMIsGlobalConstant(global.0) != 0
            && !LLVMGetInitializer(global.0).is_null()
            && LLVMIsExternallyInitialized(global.0) == 0
            && matches!(
                LLVMGetLinkage(global.0),
                INTERNAL | PRIVATE | EXTERNAL | LINK_ONCE_ODR | WEAK_ODR
            )
    };
    assert_eq!(fixed, global.fixed_table().is_some());
}

fn uses_int64(function: Value<'_>) -> bool {
    use opcode::*;
    for inst in function.instructions() {
        if !Type::of(inst.value()).wide() && !inst.operands().any(|v| Type::of(v).wide()) {
            continue;
        }
        match inst.opcode() {
            LSHR | ASHR | UDIV | SDIV | UREM | SREM | UI_TO_FP | SI_TO_FP | FP_TO_UI | FP_TO_SI
            | BITCAST | LOAD | STORE => return true,
            CALL => {
                let name = inst.callee_name();
                let index = (name.starts_with(b"air.vload")
                    || name.starts_with(b"air.vstore")
                    || name.starts_with(b"air.async_wg_"))
                    && !name.windows(3).any(|s| s == b"i64");
                if !name.starts_with(b"llvm.lifetime.")
                    && !name.starts_with(b"air.is_uniform.")
                    && !index
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn stores_device_memory(function: Value<'_>) -> bool {
    for inst in function.instructions() {
        // SAFETY: LLVM's class query borrows a live instruction.
        let store = unsafe { !LLVMIsAStoreInst(inst.value().0).is_null() };
        let index = if store {
            1
        } else if inst.is_memory_intrinsic() {
            0
        } else {
            continue;
        };
        if Type::of(inst.operands().nth(index).unwrap()).address_space == 1 {
            return true;
        }
    }
    false
}

pub(super) fn compare_function(function: Value<'_>) {
    assert_eq!(uses_int64(function), analysis::uses_int64(function));
    assert_eq!(
        stores_device_memory(function),
        analysis::stores_device_memory(function)
    );
}

fn is_fcmp(inst: Instruction<'_>) -> bool {
    // SAFETY: The use list retains each instruction during this query.
    unsafe { !LLVMIsAFCmpInst(inst.value().0).is_null() }
}

fn sqrt_feeds_compare(root: Value<'_>) -> bool {
    for user in root.instruction_users() {
        if is_fcmp(user) {
            return true;
        }
        // SAFETY: The class test accepts any instruction in the use list.
        if unsafe { LLVMIsABinaryOperator(user.value().0).is_null() } {
            continue;
        }
        if matches!(user.opcode(), opcode::FADD | opcode::FSUB)
            && user.value().instruction_users().any(is_fcmp)
        {
            return true;
        }
    }
    false
}

fn opaque_use(value: Value<'_>, depth: u32) -> Option<&'static CStr> {
    use opcode::*;
    for user in value.instruction_users() {
        let kind = match user.opcode() {
            CALL => {
                let name = user.callee_name();
                if !name.starts_with(b"air.")
                    || !(name.windows(7).any(|s| s == b"texture")
                        || name.windows(5).any(|s| s == b"depth"))
                {
                    continue;
                }
                Some(if Type::of(value).address_space == 2 {
                    c"sampler"
                } else {
                    c"texture"
                })
            }
            PHI | SELECT | BITCAST | FREEZE if depth < 8 => opaque_use(user.value(), depth + 1),
            _ => None,
        };
        if kind.is_some() {
            return kind;
        }
    }
    None
}

pub(super) fn compare_value(value: Value<'_>) {
    compare_shape(value);
    assert_eq!(
        sqrt_feeds_compare(value),
        analysis::sqrt_feeds_compare(value)
    );
}

pub(super) fn is_pointer(value: Value<'_>) -> bool {
    // SAFETY: The walker borrows each live value from its module.
    unsafe { LLVMGetTypeKind(LLVMTypeOf(value.0)) == 12 }
}

pub(super) fn compare_opaque(value: Value<'_>) {
    assert_eq!(opaque_use(value, 0), analysis::opaque_use(value, 0));
}
