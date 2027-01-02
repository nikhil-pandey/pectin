//! LLVM constants, aggregate members, global initializers and target layout.

use super::{
    Handle, Instruction, LLVMGetAggregateElement, LLVMGetElementType, LLVMGetIntTypeWidth,
    LLVMGetOperand, LLVMGetTypeKind, LLVMGetVectorSize, LLVMIsAConstantExpr,
    LLVMIsAConstantPointerNull, LLVMTypeOf, Value, opcode,
};
use core::ffi::{CStr, c_char};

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
    fn LLVMGlobalGetValueType(global: Handle) -> Handle;
    fn LLVMGetAlignment(value: Handle) -> u32;
    fn LLVMGetAllocatedType(alloca: Handle) -> Handle;
    fn LLVMGetNumIndices(inst: Handle) -> u32;
    fn LLVMGetIndices(inst: Handle) -> *const u32;
    fn LLVMGetConstOpcode(value: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, index: u32) -> Handle;
    fn LLVMConstNull(ty: Handle) -> Handle;
    fn LLVMGetUndef(ty: Handle) -> Handle;
    fn LLVMPrintTypeToString(ty: Handle) -> *mut c_char;
    fn LLVMPrintValueToString(value: Handle) -> *mut c_char;
    fn LLVMDisposeMessage(message: *mut c_char);
    safe static pectin_air_inline_half: extern "C" fn(f32) -> u16;
}

pub(crate) fn half_bits(value: f32) -> u16 {
    pectin_air_inline_half(value)
}

pub(crate) struct Members<'m> {
    value: Value<'m>,
    count: u32,
}

impl<'m> Instruction<'m> {
    pub(crate) fn alignment(self) -> u32 {
        assert!(matches!(self.opcode(), opcode::LOAD | opcode::STORE));
        // SAFETY: Only a live memory instruction has its alignment read.
        unsafe { LLVMGetAlignment(self.value().0) }
    }

    pub(crate) fn indices(self) -> &'m [u32] {
        assert!(matches!(
            self.opcode(),
            opcode::INSERT_VALUE | opcode::EXTRACT_VALUE
        ));
        // SAFETY: LLVM lends the index array of this insert or extract
        // until the module is edited. Zero indices need no backing pointer.
        unsafe {
            let count = LLVMGetNumIndices(self.value().0);
            if count == 0 {
                &[]
            } else {
                core::slice::from_raw_parts(LLVMGetIndices(self.value().0), count as usize)
            }
        }
    }

    /// # Safety
    /// Supply this module's live target layout for the alloca's sized type.
    pub(crate) unsafe fn allocated_size(self, layout: Handle) -> u64 {
        assert!(self.opcode() == opcode::ALLOCA);
        // SAFETY: This alloca belongs to the module using the supplied layout.
        unsafe { LLVMABISizeOfType(layout, LLVMGetAllocatedType(self.value().0)) }
    }
}

impl<'m> Value<'m> {
    pub(crate) fn float_array(self, member: Option<u32>) -> Option<u32> {
        if !self.present() {
            return None;
        }
        // SAFETY: Query only an in-range field of a struct and the element
        // type and length of an array. LLVM owns all the referenced types.
        unsafe {
            let mut ty = LLVMTypeOf(self.0);
            if let Some(index) = member {
                if LLVMGetTypeKind(ty) != 10 || index >= LLVMCountStructElementTypes(ty) {
                    return None;
                }
                ty = LLVMStructGetTypeAtIndex(ty, index);
            }
            (LLVMGetTypeKind(ty) == 11 && LLVMGetTypeKind(LLVMGetElementType(ty)) == 2)
                .then(|| LLVMGetArrayLength2(ty) as u32)
        }
    }

    pub(crate) fn pointer_expression(self) -> Option<(Self, u32)> {
        // SAFETY: Only a constant-expression pointer has its opcode read.
        // Each accepted expression has a live base in operand zero.
        unsafe {
            if !self.is_pointer() || LLVMIsAConstantExpr(self.0).is_null() {
                return None;
            }
            let op = LLVMGetConstOpcode(self.0);
            match op {
                opcode::GET_ELEMENT_PTR | opcode::BITCAST | opcode::ADDR_SPACE_CAST => {
                    Some((Self(LLVMGetOperand(self.0, 0), self.1), op))
                }
                _ => None,
            }
        }
    }

    pub(crate) fn struct_types(
        self,
    ) -> Option<impl ExactSizeIterator<Item = super::Type> + use<'m>> {
        if !self.present() {
            return None;
        }
        // SAFETY: Only struct types expose indexed fields, all owned by
        // this immutable module. The iterator visits the checked range.
        unsafe {
            let ty = LLVMTypeOf(self.0);
            (LLVMGetTypeKind(ty) == 10).then(|| {
                (0..LLVMCountStructElementTypes(ty))
                    .map(move |index| super::read_type(LLVMStructGetTypeAtIndex(ty, index)))
            })
        }
    }

    pub(crate) fn struct_members(self) -> Option<Members<'m>> {
        if !self.constant() {
            return None;
        }
        // SAFETY: Only a constant struct has its element count queried.
        unsafe {
            let ty = LLVMTypeOf(self.0);
            (LLVMGetTypeKind(ty) == 10).then(|| Members {
                value: self,
                count: LLVMCountStructElementTypes(ty),
            })
        }
    }

    pub(crate) fn describe(self, ty: bool, output: impl FnOnce(&[u8])) {
        if !self.present() {
            return;
        }
        // SAFETY: LLVM formats this live value or its type into a new
        // terminated message. Its contents cannot escape the callback.
        unsafe {
            let text = if ty {
                LLVMPrintTypeToString(LLVMTypeOf(self.0))
            } else {
                LLVMPrintValueToString(self.0)
            };
            if !text.is_null() {
                output(CStr::from_ptr(text).to_bytes());
                LLVMDisposeMessage(text);
            }
        }
    }
}

impl<'m> Members<'m> {
    pub(crate) fn count(&self) -> u32 {
        self.count
    }

    pub(crate) fn get(&self, index: u32) -> Value<'m> {
        assert!(index < self.count);
        let value = self.value;
        // SAFETY: The caller selected a field of this live constant struct.
        // LLVM owns the projected element or the replacement of its exact type.
        unsafe {
            let mut member = LLVMGetAggregateElement(value.0, index);
            if member.is_null() {
                let ty = LLVMStructGetTypeAtIndex(LLVMTypeOf(value.0), index);
                member = if value.aggregate_zero() {
                    LLVMConstNull(ty)
                } else {
                    LLVMGetUndef(ty)
                };
            }
            Value(member, value.1)
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Global<'m> {
    value: Value<'m>,
    layout: Handle,
}

impl<'m> Global<'m> {
    /// # Safety
    /// Supply a global variable and its module's target data. Both must stay
    /// live and immutable for 'm, with fixed-size types for layout queries.
    pub(crate) unsafe fn borrow(value: Value<'m>, layout: Handle) -> Self {
        Self { value, layout }
    }

    pub(crate) fn name(self) -> &'m [u8] {
        self.value.name().unwrap_or_default()
    }

    pub(crate) fn space(self) -> super::Scalar {
        self.value.scalar()
    }

    pub(crate) fn allocation(self) -> (u32, u64) {
        // SAFETY: The borrowed global's value type is sized by this layout.
        unsafe {
            (
                LLVMGetAlignment(self.value.0),
                LLVMABISizeOfType(self.layout, LLVMGlobalGetValueType(self.value.0)),
            )
        }
    }

    pub(crate) fn table(self) -> Option<Constant<'m>> {
        Some(Constant {
            value: self.value.fixed_table()?,
            layout: self.layout,
        })
    }

    pub(crate) fn first_word(self) -> Option<u64> {
        let init = self.value.initializer()?;
        // SAFETY: The initializer is a live LLVM constant. LLVM returns
        // null if element zero is unavailable, which also encodes zero.
        let word = Value(unsafe { LLVMGetAggregateElement(init.0, 0) }, init.1);
        Some(word.constant_uint().unwrap_or(0))
    }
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
        // SAFETY: air2nir_passes.cpp verifies the LLVM type discriminants. Only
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
