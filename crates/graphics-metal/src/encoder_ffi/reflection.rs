//! An encoder retains its immutable MTLStructType for the entire lookup.
//! Typed handles borrow that tree. Only the native adapter sends messages.
use crate::encoder::{self, Record};
use core::ffi::c_void;
use core::mem::offset_of;

type Object = *mut c_void;
type Child = unsafe extern "C" fn(Object) -> Object;

#[repr(C)]
struct Members {
    list: Object,
    count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemberInfo {
    object: Object,
    index: usize,
}

#[repr(C)]
struct Field {
    bytes: usize,
    structure: Object,
    array: Object,
}

#[repr(C)]
struct Access {
    members: unsafe extern "C" fn(Object) -> Members,
    member: unsafe extern "C" fn(Object, usize) -> MemberInfo,
    field: unsafe extern "C" fn(Object) -> Field,
    structure: Child,
    array: Child,
    element_structure: Child,
    element_array: Child,
    length: unsafe extern "C" fn(Object) -> usize,
    element: unsafe extern "C" fn(Object) -> Field,
}

const _: () = {
    assert!(size_of::<Members>() == 16 && align_of::<Members>() == 8);
    assert!(offset_of!(Members, list) == 0 && offset_of!(Members, count) == 8);
    assert!(size_of::<MemberInfo>() == 16 && align_of::<MemberInfo>() == 8);
    assert!(offset_of!(MemberInfo, object) == 0 && offset_of!(MemberInfo, index) == 8);
    assert!(size_of::<Field>() == 24 && align_of::<Field>() == 8);
    assert!(offset_of!(Field, bytes) == 0 && offset_of!(Field, structure) == 8);
    assert!(offset_of!(Field, array) == 16);
    assert!(size_of::<Access>() == 72 && align_of::<Access>() == 8);
    assert!(offset_of!(Access, members) == 0 && offset_of!(Access, member) == 8);
    assert!(offset_of!(Access, field) == 16 && offset_of!(Access, structure) == 24);
    assert!(offset_of!(Access, array) == 32 && offset_of!(Access, element_structure) == 40);
    assert!(offset_of!(Access, element_array) == 48 && offset_of!(Access, length) == 56);
    assert!(offset_of!(Access, element) == 64);
};

#[derive(Clone, Copy)]
pub(crate) struct Structure<'a>(&'a Access, Object);
#[derive(Clone, Copy)]
pub(crate) struct Member<'a>(&'a Access, MemberInfo);
#[derive(Clone, Copy)]
pub(crate) struct Array<'a>(&'a Access, Object);

impl<'a> Structure<'a> {
    pub(crate) fn members(self) -> impl Iterator<Item = Member<'a>> {
        let Self(access, structure) = self;
        // SAFETY: The retained structure owns its immutable list of members.
        let members = unsafe { (access.members)(structure) };
        (0..members.count).map(move |index| {
            // SAFETY: This index came from the count of the same immutable list.
            Member(access, unsafe { (access.member)(members.list, index) })
        })
    }
}

impl<'a> Member<'a> {
    pub(crate) fn index(self) -> usize {
        self.1.index
    }

    pub(crate) fn field(self) -> (usize, Option<Structure<'a>>, Option<Array<'a>>) {
        // SAFETY: The selected member and both children live with the same tree.
        let field = unsafe { (self.0.field)(self.1.object) };
        (
            field.bytes,
            (!field.structure.is_null()).then_some(Structure(self.0, field.structure)),
            (!field.array.is_null()).then_some(Array(self.0, field.array)),
        )
    }

    pub(crate) fn structure(self) -> Option<Structure<'a>> {
        // SAFETY: A non-nil structType belongs to this member's reflection tree.
        let child = unsafe { (self.0.structure)(self.1.object) };
        (!child.is_null()).then_some(Structure(self.0, child))
    }

    pub(crate) fn array(self) -> Option<Array<'a>> {
        // SAFETY: A non-nil arrayType belongs to this member's reflection tree.
        let child = unsafe { (self.0.array)(self.1.object) };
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

    pub(crate) fn element(self) -> (usize, Option<Structure<'a>>, Option<Array<'a>>) {
        // SAFETY: The selected array and both children live with the same tree.
        let field = unsafe { (self.0.element)(self.1) };
        (
            field.bytes,
            (!field.structure.is_null()).then_some(Structure(self.0, field.structure)),
            (!field.array.is_null()).then_some(Array(self.0, field.array)),
        )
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
