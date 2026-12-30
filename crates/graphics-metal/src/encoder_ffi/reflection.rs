//! An encoder retains its immutable MTLStructType for the entire lookup.
//! Typed handles borrow that tree. Only the native adapter sends messages.
use crate::encoder::{self, Record};
use core::ffi::c_void;
use core::mem::offset_of;

type Object = *mut c_void;
type Child = unsafe extern "C" fn(Object) -> Object;
type Number = unsafe extern "C" fn(Object) -> usize;

#[repr(C)]
struct Access {
    members: Child,
    count: Number,
    member: unsafe extern "C" fn(Object, usize) -> Object,
    index: Number,
    offset: Number,
    structure: Child,
    array: Child,
    element_structure: Child,
    element_array: Child,
    length: Number,
    stride: Number,
}

const _: () = {
    assert!(size_of::<Access>() == 88 && align_of::<Access>() == 8);
    assert!(offset_of!(Access, members) == 0 && offset_of!(Access, count) == 8);
    assert!(offset_of!(Access, member) == 16 && offset_of!(Access, index) == 24);
    assert!(offset_of!(Access, offset) == 32 && offset_of!(Access, structure) == 40);
    assert!(offset_of!(Access, array) == 48 && offset_of!(Access, element_structure) == 56);
    assert!(offset_of!(Access, element_array) == 64 && offset_of!(Access, length) == 72);
    assert!(offset_of!(Access, stride) == 80);
};

#[derive(Clone, Copy)]
pub(crate) struct Structure<'a>(&'a Access, Object);
#[derive(Clone, Copy)]
pub(crate) struct Member<'a>(&'a Access, Object);
#[derive(Clone, Copy)]
pub(crate) struct Array<'a>(&'a Access, Object);

impl<'a> Structure<'a> {
    pub(crate) fn members(self) -> impl Iterator<Item = Member<'a>> {
        let Self(access, structure) = self;
        // SAFETY: The retained structure owns its immutable list of members.
        let members = unsafe { (access.members)(structure) };
        // SAFETY: A nil list, like an empty list, reports zero members.
        let count = unsafe { (access.count)(members) };
        (0..count).map(move |index| {
            // SAFETY: This index came from the count of the same immutable list.
            Member(access, unsafe { (access.member)(members, index) })
        })
    }
}

impl<'a> Member<'a> {
    pub(crate) fn index(self) -> usize {
        // SAFETY: Only the structure's member list supplies this receiver.
        unsafe { (self.0.index)(self.1) }
    }

    pub(crate) fn offset(self) -> usize {
        // SAFETY: The member remains live with its structure.
        unsafe { (self.0.offset)(self.1) }
    }

    pub(crate) fn structure(self) -> Option<Structure<'a>> {
        // SAFETY: A non-nil structType belongs to this member's reflection tree.
        let child = unsafe { (self.0.structure)(self.1) };
        (!child.is_null()).then_some(Structure(self.0, child))
    }

    pub(crate) fn array(self) -> Option<Array<'a>> {
        // SAFETY: A non-nil arrayType belongs to this member's reflection tree.
        let child = unsafe { (self.0.array)(self.1) };
        (!child.is_null()).then_some(Array(self.0, child))
    }
}

impl<'a> Array<'a> {
    pub(crate) fn element_structure(self) -> Option<Structure<'a>> {
        // SAFETY: A nested structure lives at least as long as the containing array.
        let child = unsafe { (self.0.element_structure)(self.1) };
        (!child.is_null()).then_some(Structure(self.0, child))
    }

    pub(crate) fn element_array(self) -> Option<Array<'a>> {
        // SAFETY: A nested array lives at least as long as the containing array.
        let child = unsafe { (self.0.element_array)(self.1) };
        (!child.is_null()).then_some(Array(self.0, child))
    }

    pub(crate) fn length(self) -> usize {
        // SAFETY: Only a reflected array supplies this receiver.
        unsafe { (self.0.length)(self.1) }
    }

    pub(crate) fn stride(self) -> usize {
        // SAFETY: The array remains live with the encoder's root structure.
        unsafe { (self.0.stride)(self.1) }
    }
}

/// # Safety
/// Lend a nil or live Metal structure and its immutable, finite reflection
/// tree for the call. Supply synchronous, non-throwing property readers from
/// device.m. Each child returned must remain live until this lookup ends.
// SAFETY: Sole native/encoder.h definition. The encoder owns the tree and
// applies the result to its retained buffer only after the lookup returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_argument_field(
    access: &Access,
    root: Object,
    length: usize,
    base: usize,
    index: usize,
    size: usize,
) -> Record {
    let structure = (!root.is_null()).then_some(Structure(access, root));
    encoder::argument_field(structure, length, base, index, size)
}
