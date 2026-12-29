//! Mesa builder and native call boundaries for plain LLVM instructions.

use super::{Builder, Def, math::int_width};
use crate::air2nir::{
    constants::{self, Binding},
    instruction::{self, Index},
    texture::InlineSamplers,
};
use crate::llvm::{Value, ir::constants::Global};
use crate::storage::Storage;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr::{null, null_mut};
use core::slice;

fn vector_width(width: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16)
}

#[repr(C)]
struct GlobalResult {
    kind: u32,
    slot: u32,
    offset: *mut c_void,
    table: *mut c_void,
    size: u64,
    error: *const c_char,
}

const _: () = {
    assert!(size_of::<GlobalResult>() == 40 && align_of::<GlobalResult>() == 8);
    assert!(offset_of!(GlobalResult, slot) == 4 && offset_of!(GlobalResult, offset) == 8);
    assert!(offset_of!(GlobalResult, table) == 16 && offset_of!(GlobalResult, size) == 24);
    assert!(offset_of!(GlobalResult, error) == 32);
};

// SAFETY: air2nir.c consumes the words synchronously. The resulting
// function-local uint array is owned by the builder's shader.
unsafe extern "C" {
    fn pectin_air_constant_table(b: Builder<'_>, bytes: *const u8, words: u32) -> *mut c_void;
}

/// # Safety
/// Supply an exclusive builder at the entry cursor and a global with its
/// immutable target layout as required by Global::borrow. The two disjoint
/// inline sampler fields must be initialized and exclusively available.
// SAFETY: Sole provider of mf_air_global in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_global(
    b: Builder<'_>,
    layout: *mut c_void,
    value: Value<'_>,
    shared_size: u32,
    slots: &mut InlineSamplers,
    count: &mut u32,
) -> GlobalResult {
    // SAFETY: get verified a global variable and lends its module's layout.
    let global = unsafe { Global::borrow(value, layout) };
    let storage = Storage::default();
    let mut result = GlobalResult {
        kind: 0,
        slot: 0,
        offset: null_mut(),
        table: null_mut(),
        size: 0,
        error: null(),
    };
    // enum aval_kind and the inline sampler limit are checked by the C adapter.
    match constants::bind(global, &storage, b.compute(), shared_size, slots, count) {
        Binding::Shared { offset, end } => {
            result.kind = 4; // AV_PTR_SHARED
            result.offset = b.imm_int(offset as i32).0;
            result.size = u64::from(end);
        }
        Binding::Sampler(slot) => {
            result.kind = 9; // AV_SAMPLER
            result.slot = slot;
        }
        Binding::Table(bytes) => {
            result.kind = 5; // AV_PTR_PRIV
            // SAFETY: The storage outlives this call and holds one to 4096
            // complete, initialized words. Mesa retains no byte pointer.
            result.table =
                unsafe { pectin_air_constant_table(b, bytes.as_ptr(), (bytes.len() / 4) as u32) };
            result.offset = b.imm_int(0).0;
        }
        Binding::Unsupported => result.error = c"global variable %.60s not supported yet".as_ptr(),
        Binding::Full => result.error = c"more than 8 distinct constexpr samplers".as_ptr(),
        Binding::BadSize(size) => {
            result.size = size;
            result.error = c"constant table %.60s of %llu bytes".as_ptr();
        }
        Binding::BadInitializer => {
            result.error = c"constant table %.60s: unsupported initialiser".as_ptr();
        }
    }
    result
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
