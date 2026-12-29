//! Exclusive LLVM edits during function-constant specialization. No call
//! instruction or use-list iterator escapes the operation that erases it.

use super::{
    Handle, LLVMGetElementType, LLVMGetFirstBasicBlock, LLVMGetFirstUse, LLVMGetInitializer,
    LLVMGetTypeKind, LLVMGetVectorSize, LLVMIsAFunction, LLVMIsAGlobalVariable, LLVMTypeOf, Scalar,
    Value, opcode, read_type,
};
use crate::air2nir::specialize::{self, Cast, Error, Number};
use crate::llvm::{LLVMGetNamedMetadataNumOperands, LLVMGetNamedMetadataOperands, MAX_OPS, Module};
use crate::stitch::constants::{LIMIT, WIDTH};
use crate::storage::Diagnostic;
use core::ffi::{CStr, c_char, c_int};
use core::fmt::Write;
use core::iter::from_fn;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of, size_of};
use core::ptr::null_mut;

// SAFETY: llvm-c/Core.h uses opaque handles, LLVMBool = int and a u64
// element count for LLVMConstArray2. LLVM owns all types and constants.
unsafe extern "C" {
    fn LLVMGlobalGetValueType(global: Handle) -> Handle;
    fn LLVMPrintTypeToString(ty: Handle) -> *mut c_char;
    fn LLVMDisposeMessage(message: *mut c_char);
    fn LLVMGetArrayLength2(ty: Handle) -> u64;
    fn LLVMGetNumArgOperands(call: Handle) -> u32;
    fn LLVMConstInt(ty: Handle, value: u64, sign_extend: c_int) -> Handle;
    fn LLVMConstReal(ty: Handle, value: f64) -> Handle;
    fn LLVMConstVector(values: *mut Handle, count: u32) -> Handle;
    fn LLVMConstArray2(ty: Handle, values: *mut Handle, count: u64) -> Handle;
    fn LLVMSetInitializer(global: Handle, value: Handle);
    fn LLVMSetExternallyInitialized(global: Handle, external: c_int);
    fn LLVMSetGlobalConstant(global: Handle, constant: c_int);
    fn LLVMGetModuleContext(module: Handle) -> Handle;
    fn LLVMGetFirstFunction(module: Handle) -> Handle;
    fn LLVMGetNextFunction(function: Handle) -> Handle;
    fn LLVMGetSection(function: Handle) -> *const c_char;
    fn LLVMCreateBuilderInContext(context: Handle) -> Handle;
    fn LLVMDisposeBuilder(builder: Handle);
    fn LLVMPositionBuilderBefore(builder: Handle, instruction: Handle);
    fn LLVMConstNull(ty: Handle) -> Handle;
    fn LLVMBuildICmp(b: Handle, pred: u32, x: Handle, y: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildZExt(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildFPCast(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildSIToFP(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildUIToFP(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildFPToSI(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildFPToUI(b: Handle, x: Handle, ty: Handle, name: *const c_char) -> Handle;
    fn LLVMBuildIntCast2(
        b: Handle,
        x: Handle,
        ty: Handle,
        signed: c_int,
        name: *const c_char,
    ) -> Handle;
    fn LLVMReplaceAllUsesWith(value: Handle, replacement: Handle);
    fn LLVMInstructionEraseFromParent(instruction: Handle);
}

#[repr(C)]
pub(crate) struct Constants {
    set: [u64; LIMIT / 64],
    value: [MaybeUninit<[u8; WIDTH]>; LIMIT],
}

impl Constants {
    pub(crate) fn get(&self, index: usize) -> Option<&[u8; WIDTH]> {
        if self.set.get(index / 64)? & (1 << (index % 64)) == 0 {
            return None;
        }
        // SAFETY: Both mf_air_constant_set and mf_air_resolve_constants
        // initialize the complete row for each set bit, including padding.
        Some(unsafe { self.value[index].assume_init_ref() })
    }
}

pub(crate) struct Shader<'m>(Handle, PhantomData<&'m mut Module>);

pub(crate) struct Global<'m> {
    value: Value<'m>,
    name: Value<'m>,
    index: i64,
}

// The name and type are valid until this module is released.
pub(crate) struct Unsupported {
    name: Handle,
    ty: Handle,
}

impl Shader<'_> {
    pub(crate) fn globals(
        &mut self,
        name: &CStr,
        mut visit: impl FnMut(Global<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        // SAFETY: The module and NUL-terminated name are live. Its named
        // metadata stays fixed throughout the initializer and call edits.
        let count = unsafe { LLVMGetNamedMetadataNumOperands(self.0, name.as_ptr()) };
        if count as usize > LIMIT {
            return Err(Error::Limit(count));
        }
        let mut nodes = [Value::default(); LIMIT];
        // SAFETY: This array has LLVMValueRef layout and holds every node.
        unsafe { LLVMGetNamedMetadataOperands(self.0, name.as_ptr(), nodes.as_mut_ptr().cast()) };
        for node in &nodes[..count as usize] {
            let mut record = [Value::default(); MAX_OPS];
            let [global, _, name, index, ..] = node.record(&mut record) else {
                return Err(Error::Malformed);
            };
            if !global.is_global() {
                return Err(Error::Malformed);
            }
            visit(Global {
                value: *global,
                name: *name,
                index: index.int(-1),
            })?;
        }
        Ok(())
    }

    fn functions(&self) -> impl Iterator<Item = Value<'_>> {
        // SAFETY: The module owns its function list. This adapter never
        // inserts or erases a function, even while replacing its calls.
        let mut function = unsafe { LLVMGetFirstFunction(self.0) };
        from_fn(move || {
            if function.is_null() {
                return None;
            }
            let value = Value(function, PhantomData);
            // SAFETY: The non-null function is still in this module.
            function = unsafe { LLVMGetNextFunction(function) };
            Some(value)
        })
    }
}

impl Value<'_> {
    pub(crate) fn is_global(self) -> bool {
        // SAFETY: The class inquiry accepts every non-null live value.
        self.present() && !unsafe { LLVMIsAGlobalVariable(self.0) }.is_null()
    }

    pub(crate) fn initializer(self) -> Option<Self> {
        if !self.is_global() {
            return None;
        }
        // SAFETY: This is a live global variable. Its initializer, if any,
        // is a constant belonging to the same module.
        let value = Self(unsafe { LLVMGetInitializer(self.0) }, self.1);
        value.present().then_some(value)
    }
}

impl Global<'_> {
    pub(crate) fn index(&self) -> i64 {
        self.index
    }

    pub(crate) fn initialize(&mut self, raw: &[u8; WIDTH]) -> Result<(), Error> {
        let global = self.value.0;
        // SAFETY: globals checked the variable. Only fixed vectors and
        // arrays have their corresponding length and element types queried.
        let (ty, kind, element, count) = unsafe {
            let ty = LLVMGlobalGetValueType(global);
            let kind = LLVMGetTypeKind(ty);
            let (element, count) = match kind {
                11 => (
                    LLVMGetElementType(ty),
                    Some(LLVMGetArrayLength2(ty) as usize),
                ),
                13 => (LLVMGetElementType(ty), Some(LLVMGetVectorSize(ty) as usize)),
                _ => (ty, None),
            };
            (ty, kind, element, count)
        };
        let unsupported = || {
            Error::Unsupported(Unsupported {
                name: self.name.0,
                ty,
            })
        };
        // SAFETY: The element type borrows the global's context. An array
        // of vectors is not a scalar array, even for a one-lane vector.
        let scalar = unsafe {
            if LLVMGetTypeKind(element) == 13 {
                return Err(unsupported());
            }
            read_type(element).scalar
        };
        let numbers = specialize::decode(scalar, count, raw).ok_or_else(unsupported)?;
        let n = count.unwrap_or(1);
        let mut elements = [null_mut(); WIDTH];
        for (out, number) in elements[..n].iter_mut().zip(numbers) {
            // SAFETY: Match each constructor to the checked LLVM scalar
            // type. LLVMConstReal accepts a double even for half and float.
            *out = unsafe {
                match (scalar, number) {
                    (Scalar::Integer(_), Number::Integer(v)) => LLVMConstInt(element, v, 0),
                    (Scalar::Half | Scalar::Float, Number::Real(v)) => {
                        LLVMConstReal(element, f64::from(v))
                    }
                    _ => return Err(unsupported()),
                }
            };
        }
        // SAFETY: All n elements have the exact element type in this context.
        // The initializer therefore has the global's type. LLVM copies the
        // temporary array and retains only the module-owned constants.
        unsafe {
            let init = match kind {
                11 => LLVMConstArray2(element, elements.as_mut_ptr(), n as u64),
                13 => LLVMConstVector(elements.as_mut_ptr(), n as u32),
                _ => elements[0],
            };
            LLVMSetInitializer(global, init);
            LLVMSetExternallyInitialized(global, 0);
            LLVMSetGlobalConstant(global, 1);
        }
        Ok(())
    }

    pub(crate) fn replace_defined(&mut self, defined: bool) {
        for call in calls(self.value, Some(specialize::DEFINED)) {
            if call.is_null() {
                break;
            }
            // SAFETY: The snapshot contains distinct live AIR definition
            // queries. Each replacement uses the call's own integer type.
            unsafe {
                let ty = LLVMTypeOf(call);
                if LLVMGetTypeKind(ty) == 8 {
                    replace(call, LLVMConstInt(ty, u64::from(defined), 0));
                }
            }
        }
    }
}

// Freeze the first 64 matching uses in LLVM order before mutating the list.
// A call used more than once by the same value must only be erased once.
fn calls(value: Value<'_>, name: Option<&[u8]>) -> [Handle; 64] {
    let mut calls = [null_mut(); 64];
    let mut n = 0;
    for user in value
        .instruction_users()
        .filter(|i| i.opcode() == opcode::CALL && name.is_none_or(|name| name == i.callee_name()))
        .take(64)
    {
        let call = user.value().0;
        if !calls[..n].contains(&call) {
            calls[n] = call;
            n += 1;
        }
    }
    calls
}

/// # Safety
/// The instruction belongs to the exclusively edited module. Its replacement
/// is a live value of the same type. No handle to this instruction or
/// iterator into its use list may be used after this call.
unsafe fn replace(call: Handle, result: Handle) {
    // An identity cast in an unreachable block can return the call itself.
    if result == call {
        return;
    }
    // SAFETY: Both values are distinct and have the same type. All uses
    // are replaced before the original instruction is erased.
    unsafe {
        LLVMReplaceAllUsesWith(call, result);
        LLVMInstructionEraseFromParent(call);
    }
}

/// # Safety
/// The builder and live call must belong to the exclusively edited module.
/// As for replace, no cursor may still depend on this call after the edit.
unsafe fn lower_call(builder: Handle, call: Handle, cast: Cast) {
    // SAFETY: Only use argument zero of a call with actual arguments.
    // Vector accessors require fixed or scalable vectors. LLVM cast
    // builders require matching lane counts and compatible scalar kinds.
    let (x, source, dest, from, to) = unsafe {
        if LLVMGetNumArgOperands(call) == 0 {
            return;
        }
        let x = super::LLVMGetOperand(call, 0);
        let source = LLVMTypeOf(x);
        let dest = LLVMTypeOf(call);
        let mut from = LLVMGetTypeKind(source);
        let mut to = LLVMGetTypeKind(dest);
        if matches!(from, 13 | 17) {
            if from != to || LLVMGetVectorSize(source) != LLVMGetVectorSize(dest) {
                return;
            }
            from = LLVMGetTypeKind(LLVMGetElementType(source));
            to = LLVMGetTypeKind(LLVMGetElementType(dest));
        }
        (x, source, dest, from, to)
    };

    // The encoded operation selects signedness, but its name alone cannot
    // establish the operand types required by the LLVM builders.
    let name = c"".as_ptr();
    // SAFETY: The caller supplies a live insertion point. Each arm checks
    // the LLVM scalar kinds above, with LLVMIntNE = 33 in air_lower.h.
    // The result has the type of the call that it replaces.
    unsafe {
        LLVMPositionBuilderBefore(builder, call);
        let result = match (cast, from, to) {
            (Cast::Normalize, 8 | 12, 8) => {
                let nonzero = LLVMBuildICmp(builder, 33, x, LLVMConstNull(source), name);
                LLVMBuildZExt(builder, nonzero, dest, name)
            }
            // FPExt and FPTrunc cannot convert between different types
            // of the same width: half/bfloat or fp128/ppc_fp128. LLVM
            // folds a cast between identical types to its operand.
            (Cast::Float, 1, 18)
            | (Cast::Float, 18, 1)
            | (Cast::Float, 5, 6)
            | (Cast::Float, 6, 5) => return,
            (Cast::Float, 1..=6 | 18, 1..=6 | 18) => LLVMBuildFPCast(builder, x, dest, name),
            (Cast::SignedToFloat, 8, 1..=6 | 18) => LLVMBuildSIToFP(builder, x, dest, name),
            (Cast::UnsignedToFloat, 8, 1..=6 | 18) => LLVMBuildUIToFP(builder, x, dest, name),
            (Cast::FloatToSigned, 1..=6 | 18, 8) => LLVMBuildFPToSI(builder, x, dest, name),
            (Cast::FloatToUnsigned, 1..=6 | 18, 8) => LLVMBuildFPToUI(builder, x, dest, name),
            (Cast::Integer { signed }, 8, 8) => {
                LLVMBuildIntCast2(builder, x, dest, signed.into(), name)
            }
            _ => return,
        };
        replace(call, result);
    }
}

impl Shader<'_> {
    fn constructor(function: Value<'_>) -> bool {
        // SAFETY: Check the value is a live function before querying its
        // section. LLVM owns the returned C string for this borrow.
        unsafe {
            if !function.present() || LLVMIsAFunction(function.0).is_null() {
                return false;
            }
            let section = LLVMGetSection(function.0);
            !section.is_null() && CStr::from_ptr(section).to_bytes() == specialize::CONSTRUCTOR
        }
    }

    fn evaluated(&self) -> bool {
        self.functions().all(|f| {
            // SAFETY: The module owns this function and its blocks and uses.
            // A remaining definition only matters when something calls it.
            !Self::constructor(f)
                || unsafe {
                    LLVMGetFirstBasicBlock(f.0).is_null() || LLVMGetFirstUse(f.0).is_null()
                }
        })
    }

    pub(crate) fn rewrite_calls(&mut self) {
        // SAFETY: The exclusive module keeps its context alive until the
        // builder has been disposed after both passes.
        let builder = unsafe { LLVMCreateBuilderInContext(LLVMGetModuleContext(self.0)) };
        for function in self.functions() {
            if !function
                .name()
                .unwrap_or_default()
                .starts_with(specialize::NORMALIZE)
            {
                continue;
            }
            for call in calls(function, None) {
                if call.is_null() {
                    break;
                }
                // SAFETY: This snapshot holds distinct live calls from
                // this module. None is used again after replacement.
                unsafe { lower_call(builder, call, Cast::Normalize) };
            }
        }
        for function in self.functions().filter(|&f| Self::constructor(f)) {
            for inst in function.instructions() {
                if let Some(cast) = specialize::cast(inst.callee_name()) {
                    // SAFETY: A non-empty callee name implies a call. The
                    // cursor already advanced and this handle does not escape.
                    unsafe { lower_call(builder, inst.value().0, cast) };
                }
            }
        }
        // SAFETY: Sole owner of the builder. Its module and context are live.
        unsafe { LLVMDisposeBuilder(builder) };
    }
}

const _: () = {
    assert!(size_of::<Constants>() == 2064 && align_of::<Constants>() == 8);
    assert!(offset_of!(Constants, value) == 16);
};

impl Module {
    pub(in crate::llvm) fn specialize<'a>(
        &mut self,
        values: Option<&Constants>,
        declared: &mut [u64; LIMIT / 64],
        diagnostic: impl FnOnce() -> Diagnostic<'a>,
    ) -> bool {
        Shader(self.module, PhantomData).specialize(values, declared, diagnostic)
    }

    pub(in crate::llvm) fn static_init_evaluated(&self) -> bool {
        Shader(self.module, PhantomData).evaluated()
    }
}

impl Shader<'_> {
    fn specialize<'a>(
        &mut self,
        values: Option<&Constants>,
        declared: &mut [u64; LIMIT / 64],
        diagnostic: impl FnOnce() -> Diagnostic<'a>,
    ) -> bool {
        let Err(error) = specialize::apply(self, values, declared) else {
            return true;
        };
        let mut message = diagnostic();
        match error {
            Error::Limit(count) => {
                let _ = write!(message, "{count} function constants (max {LIMIT})");
            }
            Error::Malformed => message.push(b"malformed !air.function_constants entry"),
            Error::Index(index) => {
                let _ = write!(message, "function constant index {index} out of range");
            }
            Error::Unsupported(unsupported) => {
                // Both operands still belong to the module being specialized.
                let name = Value(unsupported.name, PhantomData)
                    .string()
                    .unwrap_or(b"?");
                message.push(b"function constant ");
                message.push(name);
                message.push(b" of type ");
                // SAFETY: The global supplied a live type. LLVM returns an owned
                // terminated message. Copy at most 40 bytes before releasing it.
                unsafe {
                    let ty = LLVMPrintTypeToString(unsupported.ty);
                    let bytes = CStr::from_ptr(ty).to_bytes();
                    message.push(&bytes[..bytes.len().min(40)]);
                    LLVMDisposeMessage(ty);
                }
                message.push(b" not supported yet");
            }
        }
        false
    }
}

#[cfg(feature = "comparison")]
mod comparison {
    use super::{Constants, Handle, LIMIT, Shader, Value, specialize};
    use crate::storage::diagnostic;
    use core::ffi::{c_char, c_int};
    use core::marker::PhantomData;
    use core::mem::MaybeUninit;
    use core::slice;

    /// # Safety
    /// Supply an exclusive live AIR module. The optional constants have
    /// initialized masks and complete rows for all set bits. The two
    /// initialized output words and size-byte error buffer are exclusive
    /// and disjoint from those inputs.
    // SAFETY: Sole definition of mf_air_specialize in air_analysis.h.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_specialize(
        module: Handle,
        values: Option<&Constants>,
        declared: &mut [u64; LIMIT / 64],
        error: *mut c_char,
        size: usize,
    ) -> bool {
        let mut shader = Shader(module, PhantomData);
        shader.specialize(values, declared, || {
            // SAFETY: The comparison lends its exclusive error buffer.
            unsafe { diagnostic(error, size) }
        })
    }

    /// # Safety
    /// Supply a live LLVM module whose functions, blocks and uses are immutable
    /// during this query.
    // SAFETY: Sole definition of mf_air_static_init_evaluated in air_analysis.h.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_static_init_evaluated(module: Handle) -> bool {
        Shader(module, PhantomData).evaluated()
    }

    /// # Safety
    /// Supply an exclusive array of count initialized LLVM metadata operands,
    /// borrowing one immutable module. The writable count must be disjoint.
    // SAFETY: Sole definition of mf_air_fc_predicate in air_analysis.h.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_fc_predicate(
        ops: *mut Value<'_>,
        count: &mut u32,
        at: u32,
    ) -> c_int {
        // SAFETY: The active prefix is initialized and writable. A u32 count
        // of pointer-sized elements fits isize on the supported 64-bit targets.
        let ops = unsafe { slice::from_raw_parts_mut(ops, *count as usize) };
        match specialize::predicate(ops, at as usize) {
            Some((present, n)) => {
                *count = n as u32;
                present.into()
            }
            None => -1,
        }
    }

    /// # Safety
    /// Supply a nullable value from a live immutable LLVM module and an
    /// exclusive writable output slot. A failed query leaves the slot untouched.
    // SAFETY: Sole definition of mf_air_integer_expression in air_analysis.h.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_integer_expression(
        value: Value<'_>,
        out: &mut MaybeUninit<i64>,
    ) -> bool {
        let Some(index) = specialize::integer_expression(value) else {
            return false;
        };
        out.write(index);
        true
    }
}
