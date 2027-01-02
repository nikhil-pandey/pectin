//! Lifetime-bound access to the translator's private arrays, memory builders
//! and AIR addresses. The builder owns every dereference and definition.

use super::{Builder, Def};
use crate::air2nir::pointer::{lower::Address, memory::Memory};
use crate::llvm::pointer::PrivateVariable;
use core::ffi::c_void;
use core::marker::PhantomData;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct PrivateArray<'a>(PrivateVariable, PhantomData<fn(&'a ()) -> &'a ()>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Word<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

fn valid(width: u32, bits: u32, align: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16) && matches!(bits, 8 | 16 | 32 | 64) && align.is_power_of_two()
}

builders! {
    "pectin_nir_math_";
    private_word(array: PrivateArray<'a>, offset: Def<'a>) -> Word;
    load_ubo(index: Def<'a>, off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_ssbo(index: Def<'a>, off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_shared(off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_global(addr: Def<'a>, n: u32, bits: u32, align: u32) -> Def if
        valid(n, bits, align) || (bits == 1 && valid(n, 8, align));
}

inline! {
    load_word => load_deref(word: Word<'a>) -> Def;
}

alu! { nir_build_alu2,
    pack_64_2x32_split(x: Def<'a>, y: Def<'a>) -> Def where assert!(x.bits() == 32 && y.bits() == 32);
}

// SAFETY: Matches air_math_abi.c. Definitions and dereferences are borrowed
// synchronously, and each store appends an instruction in the same shader.
unsafe extern "C" {
    safe static pectin_air_inline_channels:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, u16) -> Def<'a>;
    fn pectin_nir_compute(b: Builder<'_>) -> bool;
    fn pectin_nir_store_word<'a>(b: Builder<'a>, word: Word<'a>, value: Def<'a>);
    fn pectin_nir_store_ssbo<'a>(
        b: Builder<'a>,
        value: Def<'a>,
        slot: Def<'a>,
        off: Def<'a>,
        align: u32,
    );
    fn pectin_nir_store_shared<'a>(b: Builder<'a>, value: Def<'a>, off: Def<'a>, align: u32);
    fn pectin_nir_store_global<'a>(b: Builder<'a>, value: Def<'a>, addr: Def<'a>, align: u32);
}

impl<'a> Builder<'a> {
    pub(crate) fn channels(self, value: Def<'a>, mask: u32) -> Def<'a> {
        assert!(mask != 0 && mask >> value.components() == 0 && mask.count_ones() <= 4);
        // SAFETY: Only live lanes are selected. Mesa supports at most 16.
        let result = unsafe { pectin_air_inline_channels(self, value, mask as u16) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn compute(self) -> bool {
        // SAFETY: The builder keeps its shader and stage live.
        unsafe { pectin_nir_compute(self) }
    }

    pub(crate) fn store_word(self, word: Word<'a>, value: Def<'a>) {
        assert!(value.bits() == 32 && value.components() == 1);
        // SAFETY: The dereference names a uint in this shader's private array.
        unsafe { pectin_nir_store_word(self, word, value) }
    }

    pub(crate) fn store_ssbo(self, value: Def<'a>, slot: Def<'a>, off: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_ssbo(self, value, slot, off, align) }
    }

    pub(crate) fn store_shared(self, value: Def<'a>, off: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_shared(self, value, off, align) }
    }

    pub(crate) fn store_global(self, value: Def<'a>, addr: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_global(self, value, addr, align) }
    }
}

/// # Safety
/// Any non-null private identity must be a live function-local uint array
/// from the shader of the corresponding address, for the entire borrow.
pub(super) unsafe fn decode<'a>(address: Address<'a>) -> Memory<'a> {
    let private = address.root.private;
    let array =
        (private != PrivateVariable::default()).then_some(PrivateArray(private, PhantomData));
    Memory { address, array }
}
