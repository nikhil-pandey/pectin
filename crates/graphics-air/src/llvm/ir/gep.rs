//! Borrow the target layout for an instruction or constant-expression GEP.

use super::{
    Handle, LLVMGetElementType, LLVMGetNumOperands, LLVMGetOperand, LLVMGetTypeKind, Value,
};

// SAFETY: llvm-c/Core.h and llvm-c/Target.h use opaque borrowed handles,
// unsigned struct indices and 64-bit sizes. air2nir_passes.cpp checks the type IDs.
unsafe extern "C" {
    fn LLVMGetGEPSourceElementType(gep: Handle) -> Handle;
    fn LLVMCountStructElementTypes(ty: Handle) -> u32;
    fn LLVMStructGetTypeAtIndex(ty: Handle, field: u32) -> Handle;
    fn LLVMABISizeOfType(layout: Handle, ty: Handle) -> u64;
    fn LLVMOffsetOfElement(layout: Handle, ty: Handle, field: u32) -> u64;
}

pub(crate) enum Index<'m> {
    Field(u64),
    Element(Value<'m>, u64),
}

/// # Safety
/// The instruction or constant expression must be a live getelementptr
/// with a fixed-size source type and matching target data. Both it and the
/// layout must stay valid and unchanged until the iterator is dropped.
pub(crate) unsafe fn indices<'m>(
    gep: Value<'m>,
    layout: Handle,
) -> impl Iterator<Item = Option<Index<'m>>> {
    // SAFETY: Both forms are LLVM Users with an indexed source type.
    let (mut ty, count) = unsafe {
        (
            LLVMGetGEPSourceElementType(gep.0),
            LLVMGetNumOperands(gep.0),
        )
    };
    (1..count).map(move |i| {
        // SAFETY: The base pointer occupies operand zero. Every subsequent
        // operand borrows the same module, and the count bounds this access.
        let index = Value(unsafe { LLVMGetOperand(gep.0, i as u32) }, gep.1);
        // The first index steps through whole source objects. Later ones
        // descend one field or element at a time.
        if i > 1 {
            // SAFETY: Only inspect elements of arrays and fixed vectors.
            // Struct layout and type queries require a valid field number.
            unsafe {
                match LLVMGetTypeKind(ty) {
                    10 => {
                        let field = u32::try_from(index.constant_uint()?).ok()?;
                        if field >= LLVMCountStructElementTypes(ty) {
                            return None;
                        }
                        let offset = LLVMOffsetOfElement(layout, ty, field);
                        ty = LLVMStructGetTypeAtIndex(ty, field);
                        return Some(Index::Field(offset));
                    }
                    11 | 13 => ty = LLVMGetElementType(ty),
                    _ => return None,
                }
            }
        }
        // SAFETY: The current type is the fixed-size source or one of its
        // sized descendants, and belongs to the borrowed target layout.
        let stride = unsafe { LLVMABISizeOfType(layout, ty) };
        Some(Index::Element(index, stride))
    })
}
