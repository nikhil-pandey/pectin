//! Borrow one immutable function signature and materialize each planned
//! binding at the current Mesa cursor before inspecting the next record.

use super::{Handle, LLVMGetElementType, LLVMGetTypeKind, Value, read_type};
use crate::air2nir::interface::{
    self, Error, Interface, Outputs, Plan, Problem, ReturnType, Varyings,
};
use crate::llvm::MAX_OPS;
use crate::nir::values::{MEMBERS, Values};
use core::marker::PhantomData;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Varyings>() == 4100 && align_of::<Varyings>() == 4);
    assert!(size_of::<Interface>() == 96 && align_of::<Interface>() == 8);
    assert!(offset_of!(Interface, offsets) == 16 && offset_of!(Interface, targets) == 48);
    assert!(offset_of!(Interface, members) == 80 && offset_of!(Interface, stage) == 84);
    assert!(offset_of!(Interface, int64) == 88 && offset_of!(Interface, per_sample) == 92);
    assert!(size_of::<Plan>() == 32 && align_of::<Plan>() == 8);
    assert!(offset_of!(Plan, location) == 8 && offset_of!(Plan, components) == 16);
    assert!(offset_of!(Plan, floating) == 24 && offset_of!(Plan, sample) == 27);
};

// SAFETY: llvm-c/Core.h borrows opaque handles from the same live module.
unsafe extern "C" {
    fn LLVMGlobalGetValueType(function: Handle) -> Handle;
    fn LLVMGetReturnType(ty: Handle) -> Handle;
    fn LLVMCountParams(function: Handle) -> u32;
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, index: u32) -> Handle;
    fn LLVMGetArrayLength2(ty: Handle) -> u64;
}

pub(super) struct Signature<'a> {
    function: Value<'a>,
    ret: Handle,
}

impl<'a> Signature<'a> {
    /// # Safety
    /// The entry is a function in the immutable module.
    pub(super) unsafe fn new(function: Value<'a>) -> Self {
        // SAFETY: The entry is a function. Void has no outputs to bind.
        let ret = unsafe {
            let ty = LLVMGetReturnType(LLVMGlobalGetValueType(function.0));
            if LLVMGetTypeKind(ty) == 0 {
                core::ptr::null_mut()
            } else {
                ty
            }
        };
        Self { function, ret }
    }

    fn argument(&self, index: u32) -> Value<'a> {
        // SAFETY: The caller lends a live function for the translation.
        // Only an in-range index can reach LLVMGetParam.
        unsafe {
            if index >= LLVMCountParams(self.function.0) {
                return Value::default();
            }
            Value(LLVMGetParam(self.function.0, index), PhantomData)
        }
    }

    fn result(&self, index: u32) -> Option<ReturnType> {
        if self.ret.is_null() {
            return None;
        }
        // SAFETY: The non-void return type and all its elements belong to
        // this function's module. Check aggregate kind and member bounds
        // before querying an element. AIR uses LLVMGetArrayLength's low word.
        unsafe {
            let mut ty = self.ret;
            if LLVMGetTypeKind(ty) == 10 {
                if index >= LLVMCountStructElementTypes(ty) {
                    return None;
                }
                ty = LLVMStructGetTypeAtIndex(ty, index);
            }
            let kind = LLVMGetTypeKind(ty);
            let float_array = (kind == 11 && LLVMGetTypeKind(LLVMGetElementType(ty)) == 2)
                .then(|| LLVMGetArrayLength2(ty) as u32);
            Some(ReturnType {
                ty: read_type(ty),
                scalar_float: kind == 2,
                float_array,
            })
        }
    }

    pub(super) fn bind(
        self,
        values: &mut Values<'a>,
        io: &mut Interface,
        mut varyings: Option<&mut Varyings>,
        inputs: Value<'a>,
        outputs: Value<'a>,
    ) -> Result<Outputs<'a>, Error<'a>> {
        io.prepare(self.function, inputs);
        values.int64 = io.int64;
        let mut vars = Outputs::default();
        let mut entries = [Value::default(); MAX_OPS];
        let mut tile = Default::default();
        for node in inputs.record(&mut entries) {
            if node.count() < 2 {
                continue;
            }
            let input = interface::binding(*node, false).ok_or(Problem::Predicate)?;
            let arg = self.argument(input.index);
            io.input(values.b, &mut tile, varyings.as_deref_mut(), input, arg)?
                .bind(values, arg);
        }
        if !self.ret.is_null() {
            for (index, node) in outputs
                .record(&mut entries)
                .iter()
                .take(MEMBERS)
                .enumerate()
            {
                let output = interface::binding(*node, true).ok_or(Problem::Predicate)?;
                let result = if output.present {
                    self.result(index as u32)
                } else {
                    None
                };
                let (op, plan) = io.output(varyings.as_deref_mut(), output, result)?;
                vars.bind(values, op, &plan);
            }
        }
        Ok(vars)
    }
}
