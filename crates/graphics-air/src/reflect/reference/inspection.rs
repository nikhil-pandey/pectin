//! Compare every field except storage addresses and padding.
use super::{CStr, Storage, Type, diagnosis, expected};
use crate::reflect::ffi::{free_tree, read_tree};
use core::ffi::c_char;
use core::ptr::null;

/// # Safety
/// Both inputs are null or terminated names borrowed from the two live trees.
unsafe fn names(a: *const c_char, b: *const c_char) {
    assert_eq!(a.is_null(), b.is_null());
    if !a.is_null() {
        // SAFETY: Both owners are live and each string has a terminating zero.
        unsafe { assert_eq!(CStr::from_ptr(a), CStr::from_ptr(b)) }
    }
}

/// # Safety
/// Each nested member array, name and optional element must belong to its
/// tree and remain readable for the duration of this recursive walk.
unsafe fn types(a: &Type, b: &Type) {
    assert_eq!((a.data_type, a.element_type), (b.data_type, b.element_type));
    assert_eq!((a.length, a.stride), (b.length, b.stride));
    assert_eq!(
        (a.texture_type, a.texel_type),
        (b.texture_type, b.texel_type)
    );
    assert_eq!((a.depth, a.access), (b.depth, b.access));
    assert_eq!((a.size, a.align), (b.size, b.align));
    assert_eq!(
        (a.constant, a.argument_buffer),
        (b.constant, b.argument_buffer)
    );
    assert_eq!(a.element.is_null(), b.element.is_null());
    assert_eq!(a.members.is_null(), b.members.is_null());
    assert_eq!(a.member_count, b.member_count);
    // SAFETY: Both trees own all nested values through the end of compare.
    unsafe {
        names(a.name, b.name);
        if !a.element.is_null() {
            types(&*a.element, &*b.element);
        }
        for i in 0..a.member_count as usize {
            let left = &*a.members.add(i);
            let right = &*b.members.add(i);
            names(left.name, right.name);
            assert_eq!((left.offset, left.id), (right.offset, right.id));
            types(&left.ty, &right.ty);
        }
    }
}

pub(crate) fn compare(bytes: &[u8], name: Option<&CStr>, capacity: usize) -> bool {
    let memory = Storage::default();
    let tree = expected(bytes, name, &memory);
    let diagnostic = diagnosis(&tree, capacity);
    let mut actual = [0x5a_u8; 128];
    assert!(capacity <= actual.len());
    // SAFETY: The inputs are borrowed synchronously. The output is disjoint
    // and writable up to capacity, including when capacity is zero.
    let raw = unsafe {
        read_tree(
            bytes.as_ptr().cast(),
            bytes.len(),
            name.map_or(null(), CStr::as_ptr),
            actual.as_mut_ptr().cast(),
            capacity,
        )
    };
    assert_eq!(actual, diagnostic);
    assert_eq!(raw.is_null(), tree.is_err());
    if let Ok(a) = &tree {
        // SAFETY: compare owns both allocations throughout. The returned tree
        // describes count bindings, with each nested slice owned by its tree.
        unsafe {
            let b = &*raw;
            assert_eq!((a.count, a.attributes), (b.count, b.attributes));
            assert_eq!(a.bindings.is_null(), b.bindings.is_null());
            for i in 0..a.count as usize {
                let x = &*a.bindings.add(i);
                let y = &*b.bindings.add(i);
                names(x.name, y.name);
                assert_eq!(
                    (x.kind as u32, x.access, x.used),
                    (y.kind as u32, y.access, y.used)
                );
                assert_eq!((x.index, x.count), (y.index, y.count));
                assert_eq!((x.constant, x.by_value), (y.constant, y.by_value));
                assert_eq!(
                    (x.size, x.align, x.argument_buffer),
                    (y.size, y.align, y.argument_buffer)
                );
                types(&x.ty, &y.ty);
            }
        }
    }
    // SAFETY: The returned tree is either null or uniquely owned here.
    unsafe { free_tree(raw) }
    tree.is_ok()
}

/// # Safety
/// The native LLVM workload lends length readable bytes and an optional
/// terminated name. Its diagnostic capacity is bounded by 128.
// SAFETY: tests/graphics/reflect/fixtures.c calls this comparison-only entry.
#[cfg(not(test))]
#[unsafe(no_mangle)]
unsafe extern "C" fn compare_reflection(
    data: *const core::ffi::c_void,
    length: usize,
    name: *const c_char,
    capacity: usize,
) -> core::ffi::c_int {
    let bytes = if length == 0 {
        &[]
    } else {
        // SAFETY: The caller holds this readable LLVM buffer through the call.
        unsafe { core::slice::from_raw_parts(data.cast::<u8>(), length) }
    };
    let name = if name.is_null() {
        None
    } else {
        // SAFETY: The driver's comparison workload lends a terminated name.
        Some(unsafe { CStr::from_ptr(name) })
    };
    compare(bytes, name, capacity).into()
}
