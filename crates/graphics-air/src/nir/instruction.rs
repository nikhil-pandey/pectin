//! Mesa builder and native call boundaries for plain LLVM instructions.

use super::{Builder, Def, math::int_width};
use crate::air2nir::instruction::{self, Index};
use crate::llvm::Value;
use core::ffi::c_void;
use core::ptr::null_mut;
use core::slice;

fn vector_width(width: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16)
}

builders! {
    "pectin_nir_math_";
    frem(x: Def<'a>, y: Def<'a>) -> Def;
    idiv(x: Def<'a>, y: Def<'a>) -> Def;
    irem(x: Def<'a>, y: Def<'a>) -> Def;
    ishr(x: Def<'a>, y: Def<'a>) -> Def;
    umod(x: Def<'a>, y: Def<'a>) -> Def;
    undef(width: u32, bits: u32) -> Def if vector_width(width) && int_width(bits);
    bitcast_vector(x: Def<'a>, bits: u32) -> Def if
        matches!(bits, 8 | 16 | 32 | 64) && x.bits() >= 8 &&
        (x.components() * x.bits()).is_multiple_of(bits) &&
        vector_width(x.components() * x.bits() / bits);
    vector_extract(v: Def<'a>, i: Def<'a>) -> Def if
        vector_width(v.components()) && i.components() == 1;
    vector_insert(v: Def<'a>, x: Def<'a>, i: Def<'a>) -> Def if
        vector_width(v.components()) && x.components() == 1 && i.components() == 1;
    vector_insert_imm(v: Def<'a>, x: Def<'a>, i: u32) -> Def if
        vector_width(v.components()) && x.components() == 1 && i < v.components();
}

/// # Safety
/// Supply an exclusive builder, a live immutable LLVM scalar or vector
/// constant and its shape after AIR type lowering.
// SAFETY: Sole definition of air_lower.h's mf_air_numeric_constant.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_numeric_constant(
    b: Builder<'_>,
    value: Value<'_>,
    width: u32,
    bits: u32,
) -> *mut c_void {
    if !vector_width(width) || !int_width(bits) {
        return null_mut();
    }
    instruction::numeric_constant(b, value, width, bits).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply a live builder and matching operands from the same shader for
/// one of LLVMAdd through LLVMXor. The builder is exclusive for this call.
// SAFETY: Sole definition of air_lower.h's mf_air_binary.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_binary<'a>(
    b: Builder<'a>,
    op: u32,
    x: Def<'a>,
    y: Def<'a>,
) -> *mut c_void {
    instruction::binary(b, op, x, y).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply a live operand from this exclusive builder's shader, its LLVM
/// unary opcode and the destination bit width after AIR type lowering.
// SAFETY: Sole definition of air_lower.h's mf_air_unary.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_unary<'a>(
    b: Builder<'a>,
    op: u32,
    x: Def<'a>,
    bits: u32,
) -> *mut c_void {
    if !int_width(bits) {
        return null_mut();
    }
    instruction::unary(b, op, x, bits).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder, a live definition in its shader and the
/// lowered result shape and original LLVM bit counts from emit_inst.
// SAFETY: Sole definition of air_lower.h's mf_air_bitcast.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_bitcast<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    width: u32,
    bits: u32,
    source_size: u32,
    dest_size: u32,
) -> *mut c_void {
    if !vector_width(width) || !int_width(bits) {
        return null_mut();
    }
    instruction::bitcast(b, x, width, bits, source_size, dest_size).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder and a live vector in its shader. Non-null
/// element and index handles must be scalar definitions from that shader.
// SAFETY: Sole definition of air_lower.h's mf_air_element.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_element<'a>(
    b: Builder<'a>,
    vector: Def<'a>,
    element: Def<'a>,
    index: Def<'a>,
    lane: u32,
) -> *mut c_void {
    let element = (!element.0.is_null()).then_some(element);
    let index = if index.0.is_null() {
        Index::Constant(lane)
    } else {
        Index::Dynamic(index)
    };
    instruction::element(b, vector, element, index).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder and matching live vector definitions in its
/// shader. For a valid NIR width the mask must hold count initialized i32
/// entries, readable and immutable for the call.
// SAFETY: Sole definition of air_lower.h's mf_air_shuffle.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_shuffle<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    y: Def<'a>,
    mask: *const i32,
    count: u32,
    undef: i32,
) -> *mut c_void {
    if !vector_width(count) || mask.is_null() {
        return null_mut();
    }
    // SAFETY: The checked count is at most NIR_MAX_VEC_COMPONENTS and
    // emit_inst fills that prefix before calling with its stack array.
    let mask = unsafe { slice::from_raw_parts(mask, count as usize) };
    instruction::shuffle(b, x, y, mask, undef).map_or(null_mut(), |v| v.0)
}
