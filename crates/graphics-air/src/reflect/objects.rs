//! Private bridge to Metal's own reflection classes. Views borrow the parser's
//! initialized tree. The adapter never stores a pointer into that tree.
#![allow(
    unsafe_code,
    reason = "native/metal_reflection.h lends Objective-C constructors and a mutable list"
)]

use super::{Binding, Member, Reflection, Type, ffi};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{forget, offset_of};
use core::ops::Deref;
use core::slice;

type Object = *mut c_void;
type BindingConstructor = unsafe extern "C" fn(&Binding) -> Object;

#[repr(C)]
pub(super) struct Attribute {
    pub(super) slot: usize,
    pub(super) formatted: bool,
}

#[repr(C)]
struct Callbacks {
    vertex: unsafe extern "C" fn(Object) -> Object,
    attribute: unsafe extern "C" fn(Object, u32) -> Attribute,
    vertex_buffer: unsafe extern "C" fn(Object, Object, u32, u32, bool),
    member: unsafe extern "C" fn(&Member, Object) -> Object,
    structure: unsafe extern "C" fn(&Type, *mut Object) -> Object,
    texture: unsafe extern "C" fn(&Type) -> Object,
    pointer: unsafe extern "C" fn(&Type, Object) -> Object,
    array: unsafe extern "C" fn(&Type, Object) -> Object,
    stride: unsafe extern "C" fn(Object, u32),
    buffer: unsafe extern "C" fn(&Binding, u32, u32) -> Object,
    memory: BindingConstructor,
    texture_binding: BindingConstructor,
    sampler: BindingConstructor,
    attach: unsafe extern "C" fn(Object, Object),
    append: unsafe extern "C" fn(Object, Object),
    release: unsafe extern "C" fn(Object),
    count: unsafe extern "C" fn(Object) -> usize,
    binding: unsafe extern "C" fn(Object, usize) -> Object,
    kind: unsafe extern "C" fn(Object) -> usize,
    by_value: unsafe extern "C" fn(Object),
    insert: unsafe extern "C" fn(Object, *const c_char, u32, bool, bool, u32, u32),
}

const _: () = {
    assert!(size_of::<Attribute>() == 16 && align_of::<Attribute>() == 8);
    assert!(offset_of!(Attribute, slot) == 0 && offset_of!(Attribute, formatted) == 8);
    assert!(size_of::<Callbacks>() == 168 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, vertex) == 0 && offset_of!(Callbacks, attribute) == 8);
    assert!(offset_of!(Callbacks, vertex_buffer) == 16 && offset_of!(Callbacks, member) == 24);
    assert!(offset_of!(Callbacks, structure) == 32 && offset_of!(Callbacks, texture) == 40);
    assert!(offset_of!(Callbacks, pointer) == 48 && offset_of!(Callbacks, array) == 56);
    assert!(offset_of!(Callbacks, stride) == 64 && offset_of!(Callbacks, buffer) == 72);
    assert!(offset_of!(Callbacks, memory) == 80 && offset_of!(Callbacks, texture_binding) == 88);
    assert!(offset_of!(Callbacks, sampler) == 96 && offset_of!(Callbacks, attach) == 104);
    assert!(offset_of!(Callbacks, append) == 112 && offset_of!(Callbacks, release) == 120);
    assert!(offset_of!(Callbacks, count) == 128 && offset_of!(Callbacks, binding) == 136);
    assert!(offset_of!(Callbacks, kind) == 144 && offset_of!(Callbacks, by_value) == 152);
    assert!(offset_of!(Callbacks, insert) == 160);
};

// Only the parser and the accessors below can supply these borrowed views.
pub(super) struct View<'a, T>(&'a T);

impl<T> Copy for View<'_, T> {}
impl<T> Clone for View<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Deref for View<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

impl<'a> View<'a, Reflection> {
    pub(super) fn bindings(self) -> impl Iterator<Item = View<'a, Binding>> {
        // SAFETY: reflect allocates inputs.len() + 1 initialized bindings and
        // counts only the populated prefix, even when that prefix is empty.
        let values = unsafe { slice::from_raw_parts(self.bindings, self.count as usize) };
        values.iter().map(View)
    }
}

impl<'a> View<'a, Type> {
    pub(super) fn element(self) -> Option<Self> {
        // SAFETY: Non-null elements are single Type allocations in this tree.
        unsafe { self.element.as_ref() }.map(View)
    }

    pub(super) fn members(self) -> impl Iterator<Item = View<'a, Member>> {
        let values = if self.member_count == 0 {
            &[]
        } else {
            // SAFETY: Storage::value publishes a nonempty prefix only after
            // all the members and their fields have been initialized.
            unsafe { slice::from_raw_parts(self.members, self.member_count as usize) }
        };
        values.iter().map(View)
    }
}

impl<'a> View<'a, Member> {
    pub(super) fn ty(self) -> View<'a, Type> {
        View(&self.0.ty)
    }
}

impl<'a> View<'a, Binding> {
    pub(super) fn ty(self) -> View<'a, Type> {
        View(&self.0.ty)
    }
}

// SAFETY: libSystem provides the same allocator as the retained native builder.
unsafe extern "C" {
    fn calloc(count: usize, bytes: usize) -> *mut c_void;
    fn free(allocation: *mut c_void);
}

pub(super) struct Metal<'a> {
    calls: &'a Callbacks,
    descriptor: Object,
    list: Object,
}

pub(super) struct Owned<'a>(&'a Callbacks, Object);

impl Drop for Owned<'_> {
    fn drop(&mut self) {
        // SAFETY: A constructor returned one owned reference or nil.
        unsafe { (self.0.release)(self.1) }
    }
}

impl Owned<'_> {
    pub(super) fn set_stride(&self, ids: u32) {
        // SAFETY: The newly constructed array remains owned during the setter.
        unsafe { (self.0.stride)(self.1, ids) }
    }

    pub(super) fn attach(&self, structure: Owned<'_>) {
        // SAFETY: The binding retains the structure before its local owner drops.
        unsafe { (self.0.attach)(self.1, structure.1) }
    }
}

pub(super) struct Members<'a> {
    calls: &'a Callbacks,
    objects: &'a mut [Object],
    count: usize,
}

impl Members<'_> {
    pub(super) fn push(&mut self, member: Owned<'_>) {
        self.objects[self.count] = member.1;
        self.count += 1;
        // This list now owns the reference until the struct retains its members.
        forget(member);
    }
}

impl Drop for Members<'_> {
    fn drop(&mut self) {
        for &member in &self.objects[..self.count] {
            // SAFETY: Each appended member transferred its single reference.
            unsafe { (self.calls.release)(member) }
        }
        // SAFETY: This is the original calloc base and Metal copied the list.
        unsafe { free(self.objects.as_mut_ptr().cast()) }
    }
}

impl<'a> Metal<'a> {
    pub(super) fn nil(&self) -> Owned<'a> {
        Owned(self.calls, core::ptr::null_mut())
    }

    pub(super) fn members(&self, ty: View<'_, Type>) -> Option<Members<'a>> {
        let count = ty.member_count as usize + 1;
        // SAFETY: A u32 member count plus a sentinel fits in addressable
        // storage on both 64-bit targets. calloc aligns and zeros each slot.
        let objects = unsafe { calloc(count, size_of::<Object>()).cast::<Object>() };
        if objects.is_null() {
            return None;
        }
        // SAFETY: The allocation is exclusive, zero is nil, and Members
        // frees it only after the last use by initWithMembers:count:typeName:.
        let objects = unsafe { slice::from_raw_parts_mut(objects, count) };
        Some(Members {
            calls: self.calls,
            objects,
            count: 0,
        })
    }

    pub(super) fn member(&self, member: View<'_, Member>, details: Owned<'_>) -> Owned<'a> {
        // SAFETY: The name and details are live until the constructor returns.
        Owned(self.calls, unsafe {
            (self.calls.member)(member.0, details.1)
        })
    }

    pub(super) fn new_structure(&self, ty: View<'_, Type>, members: Members<'_>) -> Owned<'a> {
        assert_eq!(members.count, ty.member_count as usize);
        // SAFETY: The constructor consumes only the checked prefix, retains
        // the objects it needs and leaves the caller's pointer array intact.
        Owned(self.calls, unsafe {
            (self.calls.structure)(ty.0, members.objects.as_mut_ptr())
        })
    }

    pub(super) fn texture(&self, ty: View<'_, Type>) -> Owned<'a> {
        // SAFETY: The texture constructor copies only scalar fields.
        Owned(self.calls, unsafe { (self.calls.texture)(ty.0) })
    }

    pub(super) fn pointer(&self, ty: View<'_, Type>, element: Owned<'_>) -> Owned<'a> {
        // SAFETY: The element stays live until the pointer retains it.
        Owned(self.calls, unsafe { (self.calls.pointer)(ty.0, element.1) })
    }

    pub(super) fn array(&self, ty: View<'_, Type>, element: &Owned<'_>) -> Owned<'a> {
        // SAFETY: The caller owns the element through array initialization.
        Owned(self.calls, unsafe { (self.calls.array)(ty.0, element.1) })
    }

    pub(super) fn buffer(&self, b: View<'_, Binding>, index: u32, kind: u32) -> Owned<'a> {
        // SAFETY: The constructor copies the binding's fields and UTF-8 name.
        Owned(self.calls, unsafe { (self.calls.buffer)(b.0, index, kind) })
    }

    pub(super) fn memory(&self, b: View<'_, Binding>) -> Owned<'a> {
        // SAFETY: The parser owns the name and all fields for this call.
        Owned(self.calls, unsafe { (self.calls.memory)(b.0) })
    }

    pub(super) fn texture_binding(&self, b: View<'_, Binding>) -> Owned<'a> {
        // SAFETY: The constructor reads the name and texture metadata synchronously.
        Owned(self.calls, unsafe { (self.calls.texture_binding)(b.0) })
    }

    pub(super) fn sampler(&self, b: View<'_, Binding>) -> Owned<'a> {
        // SAFETY: The sampler's name and scalar fields remain live for this call.
        Owned(self.calls, unsafe { (self.calls.sampler)(b.0) })
    }

    pub(super) fn append(&self, binding: Owned<'_>) {
        // SAFETY: The mutable list retains the binding before its owner drops.
        unsafe { (self.calls.append)(self.list, binding.1) }
    }
}

pub(super) struct Vertex<'a> {
    calls: &'a Callbacks,
    vertex: Object,
    list: Object,
}

impl Vertex<'_> {
    pub(super) fn attribute(&self, index: u32) -> Attribute {
        // SAFETY: The parent descriptor keeps the vertex descriptor alive.
        unsafe { (self.calls.attribute)(self.vertex, index) }
    }

    pub(super) fn append(&self, slot: u32, number: u32, active: bool) {
        // SAFETY: The constructor borrows the live descriptor and mutable list.
        unsafe { (self.calls.vertex_buffer)(self.vertex, self.list, slot, number, active) }
    }
}

pub(super) struct Entry<'a>(&'a Callbacks, Object);

impl Entry<'_> {
    pub(super) fn kind(&self) -> usize {
        // SAFETY: The mutable array owns this binding throughout both scans.
        unsafe { (self.0.kind)(self.1) }
    }

    pub(super) fn make_buffer(&self) {
        // SAFETY: This binding belongs to the unpublished compute reflection.
        unsafe { (self.0.by_value)(self.1) }
    }
}

impl<'a> Metal<'a> {
    pub(super) fn vertex(&self) -> Option<Vertex<'a>> {
        if self.descriptor.is_null() {
            return None;
        }
        // SAFETY: A non-null render descriptor is borrowed for this projection.
        let vertex = unsafe { (self.calls.vertex)(self.descriptor) };
        Some(Vertex {
            calls: self.calls,
            vertex,
            list: self.list,
        })
    }

    pub(super) fn bindings(&self) -> impl Iterator<Item = Entry<'a>> {
        // SAFETY: The adapter supplies a private, mutable list and inserts no
        // objects during either traversal. A nil list reports zero entries.
        let count = unsafe { (self.calls.count)(self.list) };
        (0..count).map(|index| {
            // SAFETY: Every index is below the count of this live list.
            Entry(self.calls, unsafe {
                (self.calls.binding)(self.list, index)
            })
        })
    }

    pub(super) fn insert(
        &self,
        name: &CStr,
        index: u32,
        write: bool,
        active: bool,
        data: u32,
        bytes: u32,
    ) {
        // SAFETY: The adapter copies this NUL-terminated name and retains the
        // new binding. Each insertion follows the preceding prefix entries.
        unsafe { (self.calls.insert)(self.list, name.as_ptr(), index, write, active, data, bytes) }
    }
}

/// # Safety
/// Lend the named function's bitcode as for mf_air_reflect, a nullable render
/// descriptor and the unpublished mutable list. Use the synchronous, non-throwing
/// callbacks in graphics/metal/reflection.h. Each constructor must transfer
/// one owned reference or nil and copy or retain all inputs it keeps.
// SAFETY: This is the sole entry from the Metal adapter. No object or pointer
// borrowed from the parser survives release of the tree.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_air_metal_reflect(
    bytes: *const c_void,
    length: usize,
    name: *const c_char,
    descriptor: Object,
    list: Object,
    opencl: bool,
    calls: &Callbacks,
) -> bool {
    let mut why = [0; 160];
    // SAFETY: Bitcode and name are borrowed as required by the parser.
    // The diagnostic buffer is separate and writable for its entire length.
    let tree = unsafe { ffi::read_tree(bytes, length, name, why.as_mut_ptr(), why.len()) };
    // SAFETY: A successful parse returns a fresh owner with initialized arrays.
    let Some(reflection) = (unsafe { tree.as_ref() }) else {
        return false;
    };
    let metal = Metal {
        calls,
        descriptor,
        list,
    };
    metal.project(View(reflection), opencl);
    // SAFETY: We own the tree. The projection retained only native objects.
    unsafe { ffi::free_tree(tree) };
    if opencl {
        metal.opencl();
    }
    true
}
