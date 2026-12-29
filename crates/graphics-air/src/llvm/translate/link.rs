//! Import a visible function into the caller's LLVM context. A linked
//! definition may use fewer arguments than the Metal call site supplies.

use super::{
    Handle, LLVMCountBasicBlocks, LLVMGetFirstFunction, LLVMGetNamedFunction, LLVMGetNextFunction,
    Linked, Module, Result, error_buffer,
};
use crate::llvm::{
    LLVMCreateMemoryBufferWithMemoryRangeCopy, LLVMDisposeMemoryBuffer, LLVMDisposeModule,
    LLVMParseBitcodeInContext2,
};
use crate::storage::{self, Diagnostic};
use core::ffi::{CStr, c_char, c_int};
use core::fmt::Write;
use core::ptr::null_mut;

// SAFETY: LLVM-C borrows opaque handles, except for LLVMLinkModules2,
// which consumes the source module on both success and failure. Parameter
// indices and calling conventions are unsigned, and LLVMBool is int.
unsafe extern "C" {
    fn LLVMLinkModules2(destination: Handle, source: Handle) -> c_int;
    fn LLVMSetValueName2(value: Handle, name: *const c_char, length: usize);
    fn LLVMGlobalGetValueType(function: Handle) -> Handle;
    fn LLVMCountParamTypes(ty: Handle) -> u32;
    fn LLVMGetParamTypes(ty: Handle, params: *mut Handle);
    fn LLVMIsFunctionVarArg(ty: Handle) -> c_int;
    fn LLVMGetReturnType(ty: Handle) -> Handle;
    fn LLVMGetTypeKind(ty: Handle) -> u32;
    fn LLVMAddFunction(module: Handle, name: *const c_char, ty: Handle) -> Handle;
    fn LLVMCreateBuilderInContext(context: Handle) -> Handle;
    fn LLVMDisposeBuilder(builder: Handle);
    fn LLVMAppendBasicBlockInContext(
        context: Handle,
        function: Handle,
        name: *const c_char,
    ) -> Handle;
    fn LLVMPositionBuilderAtEnd(builder: Handle, block: Handle);
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
    fn LLVMBuildCall2(
        builder: Handle,
        ty: Handle,
        function: Handle,
        args: *mut Handle,
        count: u32,
        name: *const c_char,
    ) -> Handle;
    fn LLVMGetFunctionCallConv(function: Handle) -> u32;
    fn LLVMSetInstructionCallConv(call: Handle, convention: u32);
    fn LLVMSetFunctionCallConv(function: Handle, convention: u32);
    fn LLVMBuildRetVoid(builder: Handle) -> Handle;
    fn LLVMBuildRet(builder: Handle, value: Handle) -> Handle;
    fn LLVMSetLinkage(function: Handle, linkage: u32);
    fn LLVMPrintTypeToString(ty: Handle) -> *mut c_char;
    fn LLVMDisposeMessage(text: *mut c_char);
    fn LLVMReplaceAllUsesWith(value: Handle, replacement: Handle);
    fn LLVMDeleteFunction(function: Handle);
}

// LLVMInternalLinkage is checked in air_analysis.h.
const INTERNAL: u32 = 8;

pub(super) fn prefix(name: &[u8], limit: usize) -> &[u8] {
    &name[..name.len().min(limit)]
}

// Preserve the serial number and the first 120 bytes of the original
// symbol, including non-UTF-8 bytes. The longest serial has ten digits.
fn symbol(serial: u32, name: &[u8]) -> [u8; 160] {
    let mut bytes = [0; 160];
    // SAFETY: The local array is exclusively writable until the last push.
    let mut text = unsafe { storage::diagnostic(bytes.as_mut_ptr().cast(), bytes.len()) };
    let _ = write!(text, "air2nir.linked.{serial}.");
    text.push(prefix(name, 120));
    bytes
}

/// # Safety
/// Supply an exclusively edited module, a definition in it, the live
/// declaration's function type and the definition's generated symbol.
unsafe fn adapt(module: &mut Module, def: Handle, want: Handle, name: &CStr) -> Handle {
    // Apple GPUs ignore extra arguments. MPSGraph's reductionStitched
    // write_fn relies on this. Accept only the exact fixed-argument prefix.
    // SAFETY: Both types are function types in the destination context.
    let (have, count, result) = unsafe {
        let have = LLVMGlobalGetValueType(def);
        let supplied = LLVMCountParamTypes(want);
        let count = LLVMCountParamTypes(have);
        let result = LLVMGetReturnType(want);
        if supplied > 32
            || count >= supplied
            || LLVMIsFunctionVarArg(want) != 0
            || LLVMIsFunctionVarArg(have) != 0
            || result != LLVMGetReturnType(have)
        {
            return def;
        }
        let mut caller = [null_mut(); 32];
        let mut callee = [null_mut(); 32];
        LLVMGetParamTypes(want, caller.as_mut_ptr());
        LLVMGetParamTypes(have, callee.as_mut_ptr());
        if caller[..count as usize] != callee[..count as usize] {
            return def;
        }
        (have, count, result)
    };

    let mut wrapper_name = [0u8; 200];
    let length = name.to_bytes().len();
    wrapper_name[..length].copy_from_slice(name.to_bytes());
    let suffix = b".prefix";
    wrapper_name[length..length + suffix.len()].copy_from_slice(suffix);
    // SAFETY: This fresh function has the caller's full signature. Its
    // first count arguments and return type match the callee exactly.
    // The builder belongs to this block only. All values stay module-owned.
    unsafe {
        let wrapper = LLVMAddFunction(module.module, wrapper_name.as_ptr().cast(), want);
        let builder = LLVMCreateBuilderInContext(module.context);
        let block = LLVMAppendBasicBlockInContext(module.context, wrapper, c"".as_ptr());
        LLVMPositionBuilderAtEnd(builder, block);
        let mut args = [null_mut(); 32];
        for (index, arg) in args.iter_mut().take(count as usize).enumerate() {
            *arg = LLVMGetParam(wrapper, index as u32);
        }
        let call = LLVMBuildCall2(builder, have, def, args.as_mut_ptr(), count, c"".as_ptr());
        let convention = LLVMGetFunctionCallConv(def);
        LLVMSetInstructionCallConv(call, convention);
        if LLVMGetTypeKind(result) == 0 {
            LLVMBuildRetVoid(builder);
        } else {
            LLVMBuildRet(builder, call);
        }
        LLVMDisposeBuilder(builder);
        LLVMSetFunctionCallConv(wrapper, convention);
        LLVMSetLinkage(def, INTERNAL);
        wrapper
    }
}

/// # Safety
/// The type belongs to the destination module and out is disjoint.
unsafe fn describe(out: &mut Diagnostic<'_>, ty: Handle) {
    // SAFETY: LLVM lends a NUL-terminated string until message disposal.
    unsafe {
        let text = LLVMPrintTypeToString(ty);
        out.push(prefix(CStr::from_ptr(text).to_bytes(), 120));
        LLVMDisposeMessage(text);
    }
}

/// # Safety
/// The caller owns the destination and supplies a used declaration in it.
/// The matched descriptor has a live C name and readable nonempty bitcode
/// when present. The exclusive error buffer belongs to ctx. Do not retain
/// handles to declaration uses or module metadata across the link.
pub(super) unsafe fn import(
    ctx: Handle,
    module: &mut Module,
    decl: Handle,
    linked: &Linked,
    serial: u32,
) -> Result<()> {
    // SAFETY: The descriptor is independent of both LLVM modules.
    let name = unsafe { CStr::from_ptr(linked.name) }.to_bytes();
    let failure = |limit| {
        // SAFETY: The first error borrows the exclusive context buffer.
        let mut out = unsafe { error_buffer(ctx) };
        out.push(b"linked function ");
        out.push(prefix(name, limit));
        out
    };
    if linked.bitcode.is_null() || linked.size == 0 {
        failure(80).push(b" has no AIR bitcode");
        return Err(None);
    }

    let mut source = null_mut();
    // SAFETY: The matched descriptor lends its entire byte range. Eager
    // parsing in the destination context permits immediate buffer disposal.
    let bad = unsafe {
        let buffer = LLVMCreateMemoryBufferWithMemoryRangeCopy(
            linked.bitcode.cast(),
            linked.size,
            c"air-linked".as_ptr(),
        );
        if buffer.is_null() {
            return Err(Some(c"out of memory"));
        }
        let bad = LLVMParseBitcodeInContext2(module.context, buffer, &mut source) != 0;
        LLVMDisposeMemoryBuffer(buffer);
        bad
    };
    if bad || source.is_null() {
        failure(80).push(b": bitcode does not parse");
        return Err(None);
    }

    let bytes = symbol(serial, name);
    let unique = CStr::from_bytes_until_nul(&bytes).unwrap();
    // SAFETY: The target is queried before the source is consumed. Dispose
    // a missing definition's module here. The linker takes all other sources.
    unsafe {
        let def = LLVMGetNamedFunction(source, linked.name);
        if def.is_null() || LLVMCountBasicBlocks(def) == 0 {
            LLVMDisposeModule(source);
            let mut out = failure(80);
            out.push(b": no definition named ");
            out.push(prefix(name, 80));
            out.push(b" in its module");
            return Err(None);
        }
        LLVMSetValueName2(def, unique.as_ptr(), unique.to_bytes().len());
        if LLVMLinkModules2(module.module, source) != 0 {
            failure(80).push(b": modules do not link");
            return Err(None);
        }
    }

    // SAFETY: The destination module and the generated name remain live.
    // Reacquire the definition from the destination before any other check.
    let mut def = unsafe { LLVMGetNamedFunction(module.module, unique.as_ptr()) };
    if def.is_null() || def == decl {
        failure(80).push(b" lost while linking");
        return Err(None);
    }

    // Another symbol in the source could have replaced the declaration.
    // Use its old address only for comparison with live function handles.
    // SAFETY: The destination's function list stays unchanged during this
    // walk. Query the block count only through the reacquired handle.
    let decl = unsafe {
        let mut current = LLVMGetFirstFunction(module.module);
        while !current.is_null() && current != decl {
            current = LLVMGetNextFunction(current);
        }
        if current.is_null() || LLVMCountBasicBlocks(current) != 0 {
            failure(80).push(b": modules do not link");
            return Err(None);
        }
        current
    };

    // Compare signatures only after the linker maps the source's structure
    // types onto the destination's types.
    // SAFETY: Both functions now belong to the destination. The declaration
    // is distinct from its replacement and never accessed after deletion.
    unsafe {
        let want = LLVMGlobalGetValueType(decl);
        if LLVMGlobalGetValueType(def) != want {
            def = adapt(module, def, want, unique);
        }
        let have = LLVMGlobalGetValueType(def);
        if have != want {
            let mut out = failure(60);
            out.push(b": called as ");
            describe(&mut out, want);
            out.push(b", defined as ");
            describe(&mut out, have);
            return Err(None);
        }
        LLVMReplaceAllUsesWith(decl, def);
        LLVMDeleteFunction(decl);
        LLVMSetLinkage(def, INTERNAL);
    }
    Ok(())
}
