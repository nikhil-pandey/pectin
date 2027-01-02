//! Original function-constant specialization from graphics/compiler/air2nir.c,
//! including its metadata checks and LLVM builder restrictions.
use super::super::super::{LLVMGetIntTypeWidth, LLVMGetOperand};
use super::super::*;
use super::{CONSTANTS, count, nodes};
use crate::llvm::{
    LLVMConstIntGetSExtValue, LLVMConstIntGetZExtValue, LLVMConstTrunc, LLVMGetMDNodeNumOperands,
    LLVMGetMDNodeOperands, LLVMGetTypeContext, LLVMInt64TypeInContext, LLVMIsAConstantInt,
    LLVMIsAMDNode,
};
use std::format;
use std::vec;
use std::vec::Vec;

// SAFETY: Both LLVM-C queries borrow values in the current immutable list.
unsafe extern "C" {
    fn LLVMIsACallInst(value: Handle) -> Handle;
    fn LLVMCountBasicBlocks(function: Handle) -> u32;
}

pub(super) fn operands(node: Value<'_>, limit: usize) -> Vec<Value<'_>> {
    // SAFETY: A confirmed node owns all operands. LLVM requires storage for
    // the full list even though the original metadata queries use a prefix.
    unsafe {
        if !node.present() || LLVMIsAMDNode(node.0).is_null() {
            return Vec::new();
        }
        let mut ops = vec![Value::default(); LLVMGetMDNodeNumOperands(node.0) as usize];
        LLVMGetMDNodeOperands(node.0, ops.as_mut_ptr().cast());
        ops.truncate(limit);
        ops
    }
}

fn word(value: Value<'_>) -> Option<Handle> {
    // SAFETY: LLVM's signed and unsigned accessors require a representable
    // word. Truncate wider integer metadata in its own LLVM context.
    unsafe {
        if !value.present() || LLVMIsAConstantInt(value.0).is_null() {
            return None;
        }
        let ty = LLVMTypeOf(value.0);
        Some(if LLVMGetIntTypeWidth(ty) > 64 {
            LLVMConstTrunc(value.0, LLVMInt64TypeInContext(LLVMGetTypeContext(ty)))
        } else {
            value.0
        })
    }
}

fn integer(value: Value<'_>) -> Option<i64> {
    let word = word(value)?;
    // SAFETY: word is a verified integer of at most 64 bits.
    Some(unsafe { LLVMConstIntGetSExtValue(word) })
}

pub(super) fn expression(value: Value<'_>) -> Option<i64> {
    if value.is_global() {
        integer(value.initializer()?)
    } else {
        integer(value)
    }
}

pub(super) fn predicate(ops: &mut Vec<Value<'_>>, at: usize) -> Option<bool> {
    if ops.len() <= at + 2 || ops[at].string() != Some(b"air.function_constant") {
        return Some(true);
    }
    let fields = operands(ops[at + 1], 4);
    let pred = word(fields.first()?.initializer()?)?;
    // SAFETY: The initializer is an integer constant of at most 64 bits.
    if unsafe { LLVMConstIntGetZExtValue(pred) } == 0 {
        return Some(false);
    }
    ops.drain(at..at + 2);
    Some(true)
}

fn half(h: u16) -> f32 {
    let h = u32::from(h);
    let sign = (h >> 15) << 31;
    let exponent = (h >> 10) & 31;
    let mantissa = h & 1023;
    match exponent {
        0 if mantissa != 0 => {
            let subnormal = mantissa as f32 / 16_777_216.0;
            if sign != 0 { -subnormal } else { subnormal }
        }
        0 => f32::from_bits(sign),
        31 => f32::from_bits(sign | 0x7f80_0000 | (mantissa << 13)),
        e => f32::from_bits(sign | ((e + 112) << 23) | (mantissa << 13)),
    }
}

/// # Safety
/// The type belongs to the live context of the global receiving the initializer.
unsafe fn constant(ty: Handle, raw: &[u8]) -> Option<Handle> {
    // SAFETY: Each type accessor follows a matching kind check. Scalar
    // constructors use the exact type of the global or aggregate element.
    unsafe {
        let kind = LLVMGetTypeKind(ty);
        Some(match kind {
            13 | 11 => {
                let elem = LLVMGetElementType(ty);
                let len = if kind == 13 {
                    LLVMGetVectorSize(ty) as u64
                } else {
                    LLVMGetArrayLength2(ty)
                };
                let stride = match LLVMGetTypeKind(elem) {
                    8 => LLVMGetIntTypeWidth(elem).div_ceil(8),
                    1 => 2,
                    2 => 4,
                    _ => return None,
                } as usize;
                if len > 16 || len as usize * stride > WIDTH {
                    return None;
                }
                let mut values = [null_mut(); 16];
                for (i, slot) in values.iter_mut().enumerate().take(len as usize) {
                    *slot = constant(elem, &raw[i * stride..])?;
                }
                if kind == 13 {
                    LLVMConstVector(values.as_mut_ptr(), len as u32)
                } else {
                    LLVMConstArray2(elem, values.as_mut_ptr(), len)
                }
            }
            8 => {
                let bits = LLVMGetIntTypeWidth(ty);
                let mut value = 0;
                for (i, &byte) in raw
                    .iter()
                    .enumerate()
                    .take(bits.div_ceil(8).min(8) as usize)
                {
                    value |= u64::from(byte) << (8 * i);
                }
                LLVMConstInt(ty, if bits == 1 { value & 1 } else { value }, 0)
            }
            1 => LLVMConstReal(ty, half(u16::from_le_bytes([raw[0], raw[1]])) as f64),
            2 => LLVMConstReal(ty, f32::from_le_bytes(raw[..4].try_into().unwrap()) as f64),
            _ => return None,
        })
    }
}

fn functions(module: &Module) -> impl Iterator<Item = Value<'_>> {
    // SAFETY: The reference edits instructions only. The module retains
    // its entire function list for the duration of the iteration.
    let mut function = unsafe { LLVMGetFirstFunction(module.module) };
    from_fn(move || {
        if function.is_null() {
            return None;
        }
        let value = Value(function, PhantomData);
        // SAFETY: This cursor is still in the module's function list.
        function = unsafe { LLVMGetNextFunction(function) };
        Some(value)
    })
}

fn constructor(function: Value<'_>) -> bool {
    // SAFETY: The iterator supplies a function. Its section, when present,
    // is an LLVM-owned string whose lifetime includes this query.
    unsafe {
        let section = LLVMGetSection(function.0);
        !section.is_null() && CStr::from_ptr(section) == c"air.static_init"
    }
}

pub(super) fn evaluated(module: &Module) -> bool {
    for function in functions(module) {
        if constructor(function)
            // SAFETY: The module retains this function and its use list.
            && unsafe {
                LLVMCountBasicBlocks(function.0) != 0 && !LLVMGetFirstUse(function.0).is_null()
            }
        {
            return false;
        }
    }
    true
}

// A call can mention one operand several times. The 64-use limit applies
// before deduplication, and each instruction may only be erased once.
fn distinct_calls(value: Value<'_>, defined: bool) -> Vec<Handle> {
    let mut calls = Vec::new();
    for user in value.instruction_users() {
        // SAFETY: The use list is immutable while this snapshot is taken.
        if unsafe { LLVMIsACallInst(user.value().0).is_null() } {
            continue;
        }
        if defined && user.callee_name() != b"air.is_function_constant_defined" {
            continue;
        }
        calls.push(user.value().0);
        if calls.len() == 64 {
            break;
        }
    }
    let mut distinct = Vec::new();
    for call in calls {
        if !distinct.contains(&call) {
            distinct.push(call);
        }
    }
    distinct
}

/// # Safety
/// Supply a live call in the clone. Vector inputs and outputs must have
/// compatible shapes before being used by the cast builders.
unsafe fn cast_types(call: Handle) -> Option<(u32, u32)> {
    // SAFETY: Check for an argument before reading operand zero and query
    // vector length and element kinds only on matching vector types.
    unsafe {
        if LLVMGetNumArgOperands(call) == 0 {
            return None;
        }
        let src = LLVMTypeOf(LLVMGetOperand(call, 0));
        let dst = LLVMTypeOf(call);
        let from = LLVMGetTypeKind(src);
        let to = LLVMGetTypeKind(dst);
        if !matches!(from, 13 | 17) {
            return Some((from, to));
        }
        if from != to || LLVMGetVectorSize(src) != LLVMGetVectorSize(dst) {
            return None;
        }
        Some((
            LLVMGetTypeKind(LLVMGetElementType(src)),
            LLVMGetTypeKind(LLVMGetElementType(dst)),
        ))
    }
}

fn float_width(kind: u32) -> u32 {
    match kind {
        1 | 18 => 16,
        2 => 32,
        3 => 64,
        4 => 80,
        5 | 6 => 128,
        _ => 0,
    }
}

fn rewrite(module: &mut Module) {
    // SAFETY: The clone exclusively owns all edits. Keep the builder in
    // that context and release it before the module can be disposed.
    let builder = unsafe { LLVMCreateBuilderInContext(LLVMGetModuleContext(module.module)) };
    let empty = c"".as_ptr();
    for function in functions(module) {
        if !function
            .name()
            .unwrap_or_default()
            .starts_with(b"air.normalize_function_constant_predicate")
        {
            continue;
        }
        for call in distinct_calls(function, false) {
            // SAFETY: The snapshot contains unique calls. With a checked
            // integer or pointer argument and integer result, replace the
            // call by zext(x != 0) and discard the old handle.
            unsafe {
                let Some((8 | 12, 8)) = cast_types(call) else {
                    continue;
                };
                LLVMPositionBuilderBefore(builder, call);
                let x = LLVMGetOperand(call, 0);
                let ne = LLVMBuildICmp(builder, 33, x, LLVMConstNull(LLVMTypeOf(x)), empty);
                let result = LLVMBuildZExt(builder, ne, LLVMTypeOf(call), empty);
                LLVMReplaceAllUsesWith(call, result);
                LLVMInstructionEraseFromParent(call);
            }
        }
    }
    for function in functions(module).filter(|&f| constructor(f)) {
        for inst in function.instructions() {
            let name = inst.callee_name();
            if !name.starts_with(b"air.convert.") || name.len() <= 16 {
                continue;
            }
            let dst = name[12];
            let src = name[14..]
                .splitn(2, |&b| b == b'.')
                .nth(1)
                .and_then(|tail| tail.first())
                .copied()
                .unwrap_or(0);
            let call = inst.value().0;
            // SAFETY: The nonempty callee identifies a call. Check its
            // shape and types independently of the encoded signedness.
            let Some((from, to)) = (unsafe { cast_types(call) }) else {
                continue;
            };
            let valid = |letter, kind| {
                if letter == b'f' {
                    float_width(kind) != 0
                } else {
                    kind == 8
                }
            };
            if !valid(src, from) || !valid(dst, to) {
                continue;
            }
            // Half to bfloat and similar equal-width casts aren't FPTrunc or FPExt.
            if src == b'f' && dst == b'f' && from != to && float_width(from) == float_width(to) {
                continue;
            }
            // SAFETY: The instruction iterator already advanced. The builder
            // has a live insertion point, and each supported replacement has
            // the original call's result type. Never erase an identity cycle.
            unsafe {
                let x = LLVMGetOperand(call, 0);
                let ty = LLVMTypeOf(call);
                LLVMPositionBuilderBefore(builder, call);
                let y = match (dst, src) {
                    (b'f', b'f') => LLVMBuildFPCast(builder, x, ty, empty),
                    (b'f', b's') => LLVMBuildSIToFP(builder, x, ty, empty),
                    (b'f', b'u') => LLVMBuildUIToFP(builder, x, ty, empty),
                    (b's', b'f') => LLVMBuildFPToSI(builder, x, ty, empty),
                    (b'u', b'f') => LLVMBuildFPToUI(builder, x, ty, empty),
                    (b's' | b'u', b's' | b'u') => {
                        LLVMBuildIntCast2(builder, x, ty, (src == b's').into(), empty)
                    }
                    _ => continue,
                };
                if !y.is_null() && y != call {
                    LLVMReplaceAllUsesWith(call, y);
                    LLVMInstructionEraseFromParent(call);
                }
            }
        }
    }
    // SAFETY: The builder is not used beyond this point.
    unsafe { LLVMDisposeBuilder(builder) };
}

pub(super) fn apply(
    module: &mut Module,
    constants: Option<&Constants>,
    declared: &mut [u64; 2],
) -> Result<(), Vec<u8>> {
    let n = count(module, CONSTANTS);
    if n > 128 {
        return Err(format!("{n} function constants (max 128)").into_bytes());
    }
    for node in nodes(module, CONSTANTS, 128) {
        let ops = operands(node, 8);
        if ops.len() < 4 || !ops[0].is_global() {
            return Err(b"malformed !air.function_constants entry".to_vec());
        }
        let index = integer(ops[3]).unwrap_or(-1);
        if !(0..128).contains(&index) {
            return Err(format!("function constant index {index} out of range").into_bytes());
        }
        let i = index as usize;
        declared[i / 64] |= 1 << (i % 64);
        let defined = constants.filter(|fc| fc.set[i / 64] >> (i % 64) & 1 != 0);
        let raw = defined.map_or(&[0; WIDTH], |fc| {
            // SAFETY: The fixture fills every row of both constant tables.
            unsafe { fc.value[i].assume_init_ref() }
        });
        let global = ops[0].0;
        // SAFETY: This is a live global in our exclusive clone. Build only
        // initializers of its declared type, disposing any LLVM type message.
        unsafe {
            let ty = LLVMGlobalGetValueType(global);
            let Some(initializer) = constant(ty, raw) else {
                let name = ops[2].string().unwrap_or(b"?");
                let text = LLVMPrintTypeToString(ty);
                let bytes = CStr::from_ptr(text).to_bytes();
                let error = [
                    b"function constant ".as_slice(),
                    name,
                    b" of type ",
                    &bytes[..bytes.len().min(40)],
                    b" not supported yet",
                ]
                .concat();
                LLVMDisposeMessage(text);
                return Err(error);
            };
            LLVMSetInitializer(global, initializer);
            LLVMSetExternallyInitialized(global, 0);
            LLVMSetGlobalConstant(global, 1);
        }
        for call in distinct_calls(ops[0], true) {
            // SAFETY: The distinct snapshot is stable while replacing and
            // erasing the current call with a constant of its integer type.
            unsafe {
                let ty = LLVMTypeOf(call);
                if LLVMGetTypeKind(ty) == 8 {
                    LLVMReplaceAllUsesWith(call, LLVMConstInt(ty, defined.is_some().into(), 0));
                    LLVMInstructionEraseFromParent(call);
                }
            }
        }
    }
    rewrite(module);
    Ok(())
}
