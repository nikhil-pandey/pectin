//! LLVM type and constant queries for AIR texture arguments.

use super::{Handle, Instruction, LLVMGetTypeKind, LLVMTypeOf, Type, Value, read_type};
use crate::llvm::LLVMIsAConstantInt;
use core::ffi::c_int;

// SAFETY: LLVM-C Core.h exposes borrowed types and values. The caller owns
// the int output slot for LLVMConstRealGetDouble's conversion status.
unsafe extern "C" {
    fn LLVMGetAggregateElement(value: Handle, index: u32) -> Handle;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, index: u32) -> Handle;
    fn LLVMIsAConstantFP(value: Handle) -> Handle;
    fn LLVMConstRealGetDouble(value: Handle, lossy: *mut c_int) -> f64;
    fn LLVMIsAConstantAggregateZero(value: Handle) -> Handle;
    fn LLVMGetTypeContext(ty: Handle) -> Handle;
    fn LLVMInt64TypeInContext(context: Handle) -> Handle;
    fn LLVMConstTrunc(value: Handle, dest: Handle) -> Handle;
    fn LLVMConstIntGetZExtValue(value: Handle) -> u64;
}

impl Instruction<'_> {
    pub(crate) fn result_type(self) -> Type {
        // SAFETY: The live instruction's type belongs to the same module.
        unsafe { read_type(LLVMTypeOf(self.value.0)) }
    }

    // A sampled value is normally the first field of {value, status}.
    pub(crate) fn texture_result(self) -> Type {
        // SAFETY: The instruction is live. Read field zero only for a
        // nonempty structure. Both types are owned by the same context.
        unsafe {
            let mut ty = LLVMTypeOf(self.value.0);
            if LLVMGetTypeKind(ty) == 10 && LLVMCountStructElementTypes(ty) != 0 {
                ty = LLVMStructGetTypeAtIndex(ty, 0);
            }
            read_type(ty)
        }
    }
}

impl Value<'_> {
    fn has_type(self, kind: u32) -> bool {
        // SAFETY: The type of a live operand borrows its context.
        self.present() && unsafe { LLVMGetTypeKind(LLVMTypeOf(self.0)) == kind }
    }

    pub(crate) fn is_pointer(self) -> bool {
        self.has_type(12)
    }

    pub(crate) fn is_vector(self) -> bool {
        self.has_type(13)
    }

    pub(crate) fn is_float(self) -> bool {
        self.has_type(2)
    }

    pub(crate) fn constant_uint(self) -> Option<u64> {
        // SAFETY: Truncating a constant integer to i64 in its own context
        // folds to a constant integer. Keep the low bits used by AIR even
        // for wide operands, without exceeding the accessor's u64 range.
        unsafe {
            if !self.present() || LLVMIsAConstantInt(self.0).is_null() {
                return None;
            }
            let ty = LLVMTypeOf(self.0);
            let value = if super::LLVMGetIntTypeWidth(ty) > 64 {
                LLVMConstTrunc(self.0, LLVMInt64TypeInContext(LLVMGetTypeContext(ty)))
            } else {
                self.0
            };
            Some(LLVMConstIntGetZExtValue(value))
        }
    }

    pub(crate) fn constant_lane(self, index: u32) -> Option<u32> {
        if !self.is_vector() || !self.constant() {
            return None;
        }
        // SAFETY: This is a fixed constant vector. Check the lane first.
        // The element may be null or non-integral, as handled by constant_uint.
        let value = unsafe {
            if index >= super::LLVMGetVectorSize(LLVMTypeOf(self.0)) {
                return None;
            }
            Value(LLVMGetAggregateElement(self.0, index), self.1)
        };
        value.constant_uint().map(|v| v as u32)
    }

    pub(crate) fn zero_offset(self) -> bool {
        // SAFETY: The class query accepts any live operand.
        self.present()
            && (!unsafe { LLVMIsAConstantAggregateZero(self.0) }.is_null()
                || self.constant_uint() == Some(0))
    }

    pub(crate) fn zero_float(self) -> bool {
        // SAFETY: Convert only a verified floating-point constant, giving
        // LLVM a temporary writable LLVMBool.
        unsafe {
            self.present()
                && !LLVMIsAConstantFP(self.0).is_null()
                && LLVMConstRealGetDouble(self.0, &mut 0) == 0.0
        }
    }
}
