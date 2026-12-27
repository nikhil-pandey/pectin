//! Read-only access to a global's initializer and its module's target layout.

use super::{
    Handle, LLVMGetAggregateElement, LLVMGetElementType, LLVMGetIntTypeWidth, LLVMGetTypeKind,
    LLVMGetVectorSize, LLVMIsAConstantPointerNull, LLVMTypeOf, Value,
};
use crate::air2nir::constants;
use core::slice;

// SAFETY: llvm-c/Core.h and llvm-c/Target.h use opaque borrowed handles,
// 64-bit sizes and unsigned field indices. The Mesa adapter is a pure
// binary32-to-binary16 conversion for every input.
unsafe extern "C" {
    fn LLVMStoreSizeOfType(layout: Handle, ty: Handle) -> u64;
    fn LLVMABISizeOfType(layout: Handle, ty: Handle) -> u64;
    fn LLVMSizeOfTypeInBits(layout: Handle, ty: Handle) -> u64;
    fn LLVMOffsetOfElement(layout: Handle, ty: Handle, index: u32) -> u64;
    fn LLVMGetArrayLength2(ty: Handle) -> u64;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    safe fn pectin_air_half_bits(value: f32) -> u16;
}

pub(crate) fn half_bits(value: f32) -> u16 {
    pectin_air_half_bits(value)
}

#[derive(Clone, Copy)]
pub(crate) struct Constant<'m> {
    value: Value<'m>,
    layout: Handle,
}

pub(crate) enum Data<'m> {
    Zero,
    Integer(u64),
    Half(f64),
    Bfloat(f64),
    Float(f64),
    Double(f64),
    Aggregate(Elements<'m>),
}

pub(crate) struct Elements<'m> {
    parent: Constant<'m>,
    len: u32,
    // Only a struct uses LLVM's field offsets instead of a common stride.
    stride: Option<u64>,
}

impl<'m> Constant<'m> {
    pub(crate) fn size(self) -> u64 {
        // SAFETY: The initializer and every element have fixed, sized types
        // belonging to this module, and the caller holds its target layout.
        unsafe { LLVMStoreSizeOfType(self.layout, LLVMTypeOf(self.value.0)) }
    }

    pub(crate) fn data(self) -> Option<Data<'m>> {
        let value = self.value;
        // SAFETY: air_analysis.h verifies the LLVM type discriminants. Only
        // ask for a type's width, members or element type in its own arm.
        unsafe {
            if value.aggregate_zero()
                || value.undef_or_poison()
                || !LLVMIsAConstantPointerNull(value.0).is_null()
            {
                return Some(Data::Zero);
            }
            let ty = LLVMTypeOf(value.0);
            let (len, stride) = match LLVMGetTypeKind(ty) {
                1 => return Some(Data::Half(value.constant_float()?)),
                2 => return Some(Data::Float(value.constant_float()?)),
                3 => return Some(Data::Double(value.constant_float()?)),
                18 => return Some(Data::Bfloat(value.constant_float()?)),
                8 if LLVMGetIntTypeWidth(ty) <= 64 => {
                    return Some(Data::Integer(value.constant_uint()?));
                }
                10 => (LLVMCountStructElementTypes(ty), None),
                11 => {
                    let stride = LLVMABISizeOfType(self.layout, LLVMGetElementType(ty));
                    (LLVMGetArrayLength2(ty) as u32, Some(stride))
                }
                13 => {
                    // Fixed vectors are packed. Reject sub-byte elements.
                    let element = LLVMGetElementType(ty);
                    if !LLVMSizeOfTypeInBits(self.layout, element).is_multiple_of(8) {
                        return None;
                    }
                    (
                        LLVMGetVectorSize(ty),
                        Some(LLVMStoreSizeOfType(self.layout, element)),
                    )
                }
                _ => return None,
            };
            Some(Data::Aggregate(Elements {
                parent: self,
                len,
                stride,
            }))
        }
    }
}

impl<'m> Elements<'m> {
    pub(crate) fn len(&self) -> u32 {
        self.len
    }

    pub(crate) fn get(&self, index: u32) -> Option<(u64, Constant<'m>)> {
        if index >= self.len {
            return None;
        }
        let parent = self.parent.value;
        // SAFETY: Only array, vector or struct constants construct Elements.
        // The index is in bounds and any returned child borrows the same module.
        let child = unsafe { LLVMGetAggregateElement(parent.0, index) };
        if child.is_null() {
            return None;
        }
        let offset = match self.stride {
            Some(stride) => u64::from(index).checked_mul(stride)?,
            // SAFETY: Only a struct uses this branch, with a valid field index.
            None => unsafe { LLVMOffsetOfElement(self.parent.layout, LLVMTypeOf(parent.0), index) },
        };
        Some((
            offset,
            Constant {
                value: Value(child, parent.1),
                layout: self.parent.layout,
            },
        ))
    }
}

/// # Safety
/// Supply a live module's target data, its fixed-size global initializer
/// and a distinct writable size slot. No LLVM edits may overlap this call.
// SAFETY: Sole provider of mf_air_table_words in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_table_words(layout: Handle, value: Value<'_>, size: &mut u64) -> u32 {
    *size = Constant { value, layout }.size();
    constants::words(*size)
}

/// # Safety
/// The module and initializer obey mf_air_table_words. The caller lends
/// exclusive, zero-filled calloc storage of four bytes per word for this call.
// SAFETY: Sole provider of mf_air_table_bytes in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_table_bytes(
    layout: Handle,
    value: Value<'_>,
    bytes: *mut u8,
    words: u32,
) -> bool {
    if bytes.is_null() || !(1..=4096).contains(&words) {
        return false;
    }
    // SAFETY: The checked count is at most 16 KiB and calloc initialized
    // every byte. The slice ends before C reads or frees the allocation.
    let bytes = unsafe { slice::from_raw_parts_mut(bytes, words as usize * 4) };
    constants::write(Constant { value, layout }, bytes).is_some()
}
