//! Borrow one immutable function signature and materialize each planned
//! binding at the current Mesa cursor before inspecting the next record.

use super::{Handle, LLVMGetElementType, LLVMGetTypeKind, Value, read_type};
use crate::air2nir::interface::{
    self, Error, Input, InputOp, Interface, OutputOp, Plan, Problem, ReturnType, Varyings,
};
use crate::llvm::MAX_OPS;
use crate::nir::{Builder, Def, values::Outputs};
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

// SAFETY: llvm-c/Core.h borrows opaque handles. The callbacks in air2nir.c
// consume a single plan or shader definition synchronously and never access
// the borrowed interface or varying table.
unsafe extern "C" {
    fn LLVMGlobalGetValueType(function: Handle) -> Handle;
    fn LLVMGetReturnType(ty: Handle) -> Handle;
    fn LLVMCountParams(function: Handle) -> u32;
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, index: u32) -> Handle;
    fn LLVMGetArrayLength2(ty: Handle) -> u64;
    fn pectin_air_input(ctx: Handle, arg: Handle, op: InputOp, plan: &Plan<'_>);
    fn pectin_air_input_value(ctx: Handle, arg: Handle, value: Def<'_>);
    fn pectin_air_output(ctx: Handle, vars: &mut Outputs<'_>, op: OutputOp, plan: &Plan<'_>);
}

pub(super) struct Signature<'a, 's> {
    ctx: Handle,
    builder: Builder<'a>,
    function: Value<'a>,
    ret: Handle,
    vars: &'s mut Outputs<'a>,
}

impl<'a, 's> Signature<'a, 's> {
    /// # Safety
    /// The entry belongs to the immutable module and the context owns
    /// the builder. Native callbacks may only append to the zeroed output
    /// table through vars and never access the borrowed interface or varyings.
    pub(super) unsafe fn new(
        ctx: Handle,
        builder: Builder<'a>,
        function: Value<'a>,
        vars: &'s mut Outputs<'a>,
    ) -> Self {
        // SAFETY: The entry is a function. Void has no outputs to bind.
        let ret = unsafe {
            let ty = LLVMGetReturnType(LLVMGlobalGetValueType(function.0));
            if LLVMGetTypeKind(ty) == 0 {
                core::ptr::null_mut()
            } else {
                ty
            }
        };
        Self {
            ctx,
            builder,
            function,
            ret,
            vars,
        }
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
        io: &mut Interface,
        mut varyings: Option<&mut Varyings>,
        inputs: Value<'a>,
        outputs: Value<'a>,
    ) -> Result<(), Error<'a>> {
        io.prepare(self.function, inputs);
        let mut entries = [Value::default(); MAX_OPS];
        let mut tile = Default::default();
        for node in inputs.record(&mut entries) {
            if node.count() < 2 {
                continue;
            }
            let input = interface::binding(*node, false).ok_or(Problem::Predicate)?;
            let arg = self.argument(input.index);
            match io.input(self.builder, &mut tile, varyings.as_deref_mut(), input, arg)? {
                Input::Skip => {}
                Input::Emit(op, plan) => {
                    // SAFETY: A planned operation has a live argument and
                    // validated indices. Its metadata borrows this module.
                    unsafe { pectin_air_input(self.ctx, arg.0, op, &plan) };
                }
                Input::Value(value) => {
                    // SAFETY: The definition belongs to this shader and
                    // the argument is in the current function's signature.
                    unsafe { pectin_air_input_value(self.ctx, arg.0, value) };
                }
            }
        }
        if !self.ret.is_null() {
            for (index, node) in outputs.record(&mut entries).iter().take(24).enumerate() {
                let output = interface::binding(*node, true).ok_or(Problem::Predicate)?;
                let result = if output.present {
                    self.result(index as u32)
                } else {
                    None
                };
                let (op, plan) = io.output(varyings.as_deref_mut(), output, result)?;
                // SAFETY: The bounded prefix fits the zeroed output table.
                // Each callback appends exactly one entry, including holes.
                unsafe { pectin_air_output(self.ctx, self.vars, op, &plan) };
            }
        }
        Ok(())
    }
}
