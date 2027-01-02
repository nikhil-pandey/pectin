//! Mesa builders for plain LLVM instructions and traversal of completed shaders.
//! Mesa 26.3.2 src/compiler/nir/nir.h, Copyright © 2014 Connor Abbott.
//! src/util/list.h, Copyright 2006 VMware, Inc., Bismarck, ND. USA. All Rights Reserved.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::{
    Builder, Def,
    builder::{Implementation, pectin_air_inline_start_block},
    math::int_width,
};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

type Raw = *mut c_void;

#[repr(C)]
struct Function {
    _header: [MaybeUninit<u64>; 6],
    implementation: *mut Implementation,
}

#[repr(C)]
pub(super) struct Header {
    _links: [MaybeUninit<u64>; 3],
    pub kind: u8,
    _flags: [MaybeUninit<u8>; 7],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Source {
    _links: [MaybeUninit<u64>; 3],
    pub value: Raw,
}

const _: () = {
    assert!(align_of::<Function>() == 8 && offset_of!(Function, implementation) == 48);
    assert!(size_of::<Header>() == 32 && align_of::<Header>() == 8);
    assert!(offset_of!(Header, kind) == 24);
    assert!(size_of::<Source>() == 32 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, value) == 24);
};

// SAFETY: air_math_abi.c checks these Mesa prefixes and supplies addresses
// of the pinned inline list operations.
unsafe extern "C" {
    safe static pectin_air_inline_foreach_function_with_impl_first:
        unsafe extern "C" fn(Raw) -> *mut Function;
    safe static pectin_air_inline_foreach_function_with_impl_next:
        unsafe extern "C" fn(&mut *mut Function) -> *mut Implementation;
    safe static pectin_air_inline_block_first_instr: unsafe extern "C" fn(Raw) -> *mut Header;
    safe static pectin_air_inline_instr_next: unsafe extern "C" fn(*mut Header) -> *mut Header;
    pub(super) safe static pectin_air_inline_src_is_const: unsafe extern "C" fn(Source) -> bool;
    fn nir_block_cf_tree_next(block: Raw) -> Raw;
    pub(super) fn nir_instr_def(instr: *mut Header) -> Raw;
}

/// # Safety
/// The block and its links must remain live. Only the yielded instruction
/// can be replaced. Store its successor before handing it to the caller.
pub(super) unsafe fn block_instructions(block: Raw) -> impl Iterator<Item = *mut Header> {
    // SAFETY: Both operations stay within the block and skip its sentinels.
    unsafe {
        let first = pectin_air_inline_block_first_instr(block);
        core::iter::successors((!first.is_null()).then_some(first), |&current| {
            let next = pectin_air_inline_instr_next(current);
            (!next.is_null()).then_some(next)
        })
    }
}

/// # Safety
/// Retain the implementation and preserve the CFG throughout the walk.
/// The yielded instruction may be replaced before advancing.
pub(super) unsafe fn implementation_instructions(
    implementation: *mut Implementation,
) -> impl Iterator<Item = *mut Header> {
    // SAFETY: Each block belongs to this implementation and remains linked.
    unsafe {
        let first = pectin_air_inline_start_block(implementation);
        core::iter::successors((!first.is_null()).then_some(first), |&block| {
            let next = nir_block_cf_tree_next(block);
            (!next.is_null()).then_some(next)
        })
        .flat_map(|block| block_instructions(block))
    }
}

/// # Safety
/// Keep the shader, functions and CFGs stable. Only the current instruction
/// may be replaced. Mesa skips functions without implementations.
pub(super) unsafe fn instructions(shader: Raw) -> impl Iterator<Item = *mut Header> {
    // SAFETY: The first helper returns a function with an implementation.
    // Subsequent steps advance the same function handle in declaration order.
    unsafe {
        let mut function = pectin_air_inline_foreach_function_with_impl_first(shader);
        let first = (!function.is_null()).then(|| (*function).implementation);
        core::iter::successors(first, move |_| {
            let next = pectin_air_inline_foreach_function_with_impl_next(&mut function);
            (!next.is_null()).then_some(next)
        })
        .flat_map(|implementation| implementation_instructions(implementation))
    }
}

#[cfg(any(native_module_test, native_unordered_test, native_reflection_test))]
pub(super) mod probe {
    #[cfg(not(native_reflection_test))]
    use super::pectin_air_inline_src_is_const;
    use super::{Header, MaybeUninit, Source, offset_of};

    // Intrinsic sources are a flexible array following the operation
    // and its constant indices. Only inspect a source after matching its op.
    #[repr(C)]
    pub(crate) struct Intrinsic {
        header: Header,
        _definition: [MaybeUninit<u64>; 3],
        pub opcode: u32,
        _indices: [MaybeUninit<u8>; 52],
        sources: [Source; 0],
    }

    const _: () = {
        assert!(align_of::<Intrinsic>() == 8 && offset_of!(Intrinsic, header) == 0);
        assert!(offset_of!(Intrinsic, opcode) == 56 && offset_of!(Intrinsic, sources) == 112);
    };

    // SAFETY: air_math_abi.c exposes the pinned opcodes and a scalar
    // accessor. The source is passed by value with its use links opaque.
    unsafe extern "C" {
        #[cfg(not(native_reflection_test))]
        pub(crate) safe static pectin_air_load_ssbo: u32;
        #[cfg(native_module_test)]
        pub(crate) safe static pectin_air_load_ubo: u32;
        #[cfg(not(native_reflection_test))]
        pub(crate) safe static pectin_air_store_ssbo: u32;
        #[cfg(not(native_reflection_test))]
        safe static pectin_air_inline_src_as_uint: unsafe extern "C" fn(Source) -> u64;
    }

    /// # Safety
    /// Supply one live Mesa instruction from the current shader.
    pub(crate) unsafe fn intrinsic(raw: *mut Header) -> Option<*mut Intrinsic> {
        // SAFETY: The checked type tag identifies an intrinsic instruction.
        (unsafe { (*raw).kind } == 4).then_some(raw.cast())
    }

    /// # Safety
    /// The caller matched the opcode and its sources include this index.
    unsafe fn source_pointer(op: *mut Intrinsic, index: usize) -> *const Source {
        // SAFETY: Mesa allocates and initializes the full source tail.
        unsafe { (&raw const (*op).sources).cast::<Source>().add(index) }
    }

    /// # Safety
    /// The caller matched the opcode and its sources include this index.
    #[cfg(not(native_reflection_test))]
    pub(crate) unsafe fn source(op: *mut Intrinsic, index: usize) -> Source {
        // SAFETY: The selected source is live for this read.
        unsafe { source_pointer(op, index).read() }
    }

    #[cfg(native_reflection_test)]
    pub(crate) fn shared_stores(offset: super::Def<'_>) -> usize {
        #[repr(C)]
        struct Link {
            _prev: MaybeUninit<usize>,
            next: *const Link,
        }

        const _: () = {
            assert!(size_of::<Link>() == 16 && align_of::<Link>() == 8);
            assert!(offset_of!(Link, next) == 8);
        };

        // SAFETY: air_math_abi.c checks the use list offsets. The Mesa
        // accessors interpret the tagged instruction or if pointer.
        unsafe extern "C" {
            safe static pectin_air_store_shared: u32;
            safe static pectin_air_inline_src_is_if: unsafe extern "C" fn(*const Source) -> bool;
            safe static pectin_air_inline_src_use_instr:
                unsafe extern "C" fn(*const Source) -> *mut Header;
        }

        let mut count = 0;
        // SAFETY: The definition starts with a circular sentinel. Each
        // linked source contains its use_link at byte 8. The entire walk
        // is read-only and ignores if conditions as nir_foreach_use does.
        unsafe {
            let head = offset.0.cast::<Link>().cast_const();
            let mut link = (*head).next;
            while link != head {
                let src = link.byte_sub(8).cast::<Source>();
                link = (*link).next;
                if pectin_air_inline_src_is_if(src) {
                    continue;
                }
                let Some(op) = intrinsic(pectin_air_inline_src_use_instr(src)) else {
                    return usize::MAX;
                };
                if (*op).opcode != pectin_air_store_shared || source_pointer(op, 1) != src {
                    return usize::MAX;
                }
                count += 1;
            }
        }
        count
    }

    #[cfg(not(native_reflection_test))]
    impl Source {
        pub(crate) fn constant(self) -> Option<u64> {
            // SAFETY: Only scalar constant operands reach the literal read.
            unsafe {
                pectin_air_inline_src_is_const(self).then(|| pectin_air_inline_src_as_uint(self))
            }
        }
    }
}

pub(crate) fn vector_width(width: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16)
}

impl<'a> Builder<'a> {
    pub(crate) fn undef(self, width: u32, bits: u32) -> Def<'a> {
        assert!(vector_width(width));
        self.input_undef(width, bits)
    }
}

// Specialized-away arguments preserve the original LLVM width. A later
// plain-value lookup diagnoses unsupported vector lengths.
inline! {
    input_undef => undef(width: u32, bits: u32) -> Def where assert!(int_width(bits));
    bitcast_vector(x: Def<'a>, bits: u32) -> Def where assert!(matches!(bits, 8 | 16 | 32 | 64) && x.bits() >= 8 &&
        (x.components() * x.bits()).is_multiple_of(bits) &&
        vector_width(x.components() * x.bits() / bits));
    vector_extract(v: Def<'a>, i: Def<'a>) -> Def where
        assert!(vector_width(v.components()) && i.components() == 1);
    vector_insert(v: Def<'a>, x: Def<'a>, i: Def<'a>) -> Def where
        assert!(vector_width(v.components()) && x.components() == 1 && i.components() == 1);
    vector_insert_imm(v: Def<'a>, x: Def<'a>, i: u32) -> Def where
        assert!(vector_width(v.components()) && x.components() == 1 && i < v.components());
}

alu! { nir_build_alu2,
    frem(x: Def<'a>, y: Def<'a>) -> Def;
    idiv(x: Def<'a>, y: Def<'a>) -> Def;
    irem(x: Def<'a>, y: Def<'a>) -> Def;
    ishr(x: Def<'a>, y: Def<'a>) -> Def;
    umod(x: Def<'a>, y: Def<'a>) -> Def;
}
