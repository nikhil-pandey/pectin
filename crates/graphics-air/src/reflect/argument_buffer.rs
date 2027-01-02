//! Inspect the owned AIR tree as in tests/graphics/test_argument_buffer.c
//! at 74b0318d, before releasing its nested member and element allocations.
#![allow(
    unsafe_code,
    reason = "The renderer's native reflection tree owns counted arrays"
)]

use super::{Member, Type, ffi};
use core::ffi::CStr;

/// # Safety
/// Keep all optional element records live until the last observation.
unsafe fn check_members(members: &[Member; 6], array: &Type) -> bool {
    let mut ok = true;
    // SAFETY: The live reflected array owns its optional element record.
    let texel = unsafe { array.element.as_ref() };
    if !texel
        .is_some_and(|t| t.texture_type == 2 && t.texel_type == 3 && t.access == 0 && t.depth == 0)
    {
        std::println!("FAIL line {}: a texture's texels and kind", line!());
        ok = false;
    }
    let numbers = &members[4].ty;
    if !(numbers.data_type == 60
        && numbers.element_type == 3
        && numbers.access == 1
        && numbers.size == 4
        && numbers.align == 4
        && numbers.constant == 0
        && members[4].id == 300)
    {
        std::println!(
            "FAIL line {}: a pointer to numbers: type {}",
            line!(),
            numbers.data_type
        );
        ok = false;
    }
    let structs = &members[5].ty;
    // SAFETY: Reflection owns this optional element until the tree drops.
    let element = unsafe { structs.element.as_ref() };
    if !(structs.data_type == 60
        && structs.element_type == 1
        && element.is_some_and(|ty| ty.member_count == 1)
        && structs.constant != 0
        && structs.size == 16
        && members[5].id == 301)
    {
        std::println!(
            "FAIL line {}: a pointer to structs: type {}",
            line!(),
            structs.data_type
        );
        ok = false;
    }
    ok
}

pub fn check_argument_buffer(bytes: &[u8], error: &mut [u8; 512]) -> bool {
    // SAFETY: The input and function name are borrowed only through parsing.
    // The diagnostic and newly allocated tree are disjoint.
    let tree = unsafe {
        ffi::read_tree(
            bytes.as_ptr().cast(),
            bytes.len(),
            c"texture_fragment".as_ptr(),
            error.as_mut_ptr().cast(),
            error.len(),
        )
    };
    // SAFETY: The reflection owns count bindings, each with member_count
    // members. Keep it alive through the last nested check.
    let nested = unsafe {
        tree.as_ref()
            .filter(|root| root.count != 0)
            .map(|root| &(*root.bindings).ty)
            .filter(|ty| ty.member_count == 6)
            .map(|ty| &*ty.members.cast::<[Member; 6]>())
            .filter(|members| members[3].ty.member_count == 1)
            .map(|members| (members, &(*members[3].ty.members).ty))
    };
    let mut ok = nested.is_some_and(|(members, array)| {
        members[1].id == 1
            && members[2].id == 200
            && members[2].ty.data_type == 59
            && members[3].id == 201
            && array.data_type == 2
            && array.element_type == 58
            && array.length == 3
    });
    if !ok {
        let diagnostic = CStr::from_bytes_until_nul(error).expect("unterminated reflection error");
        std::println!(
            "FAIL line {}: reflection of an argument buffer: {}",
            line!(),
            diagnostic.to_string_lossy()
        );
    }
    if let Some((members, array)) = nested {
        // SAFETY: The reflection still owns every member and element.
        ok &= unsafe { check_members(members, array) };
    }
    // SAFETY: No borrowed member or element is read after this release.
    unsafe { ffi::free_tree(tree) };
    ok
}
