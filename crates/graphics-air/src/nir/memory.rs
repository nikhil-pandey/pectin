//! Lifetime-bound access to the translator's private arrays, memory builders
//! and AIR addresses. The builder owns every dereference and definition.
//! Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{
    Builder, Def,
    interface::{Instruction, pectin_air_inline_build_deref_var, pectin_air_inline_store_deref},
    math::pectin_air_inline_component_mask,
};
use crate::air2nir::pointer::{lower::Address, memory::Memory};
use crate::llvm::pointer::PrivateVariable;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::offset_of;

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

#[derive(Default)]
#[repr(C)]
struct SsboStore {
    _reserved: i32,
    write_mask: u32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    offset_shift: u32,
}

const _: () = {
    assert!(size_of::<SsboStore>() == 24 && align_of::<SsboStore>() == 4);
    assert!(offset_of!(SsboStore, _reserved) == 0 && offset_of!(SsboStore, write_mask) == 4);
    assert!(offset_of!(SsboStore, access) == 8 && offset_of!(SsboStore, align_mul) == 12);
    assert!(offset_of!(SsboStore, align_offset) == 16 && offset_of!(SsboStore, offset_shift) == 20);
};

// SAFETY: Matches air_math_abi.c. Definitions and dereferences are borrowed
// synchronously, and each store appends an instruction in the same shader.
unsafe extern "C" {
    safe static pectin_air_inline_channels:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, u16) -> Def<'a>;
    fn pectin_nir_compute(b: Builder<'_>) -> bool;
    safe static pectin_air_inline_build_deref_array:
        for<'a> unsafe extern "C" fn(Builder<'a>, *mut Instruction, Def<'a>) -> Word<'a>;
    safe static pectin_air_build_store_ssbo: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        SsboStore,
    ) -> *mut c_void;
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

    pub(crate) fn private_word(self, array: PrivateArray<'a>, offset: Def<'a>) -> Word<'a> {
        // SAFETY: The decoded private variable is a live uint array owned
        // by this function. Preserve the variable, shift, element order.
        let word = unsafe {
            let base = pectin_air_inline_build_deref_var(self, array.0.as_ptr());
            pectin_air_inline_build_deref_array(self, base, self.ushr_imm(offset, 2))
        };
        assert!(!word.0.is_null());
        word
    }

    pub(crate) fn store_word(self, word: Word<'a>, value: Def<'a>) {
        assert!(value.bits() == 32 && value.components() == 1);
        // SAFETY: The dereference names a uint in this shader's private array.
        unsafe { pectin_air_inline_store_deref(self, word.0, value, 1) }
    }

    fn emit_ssbo(self, value: Def<'a>, slot: Def<'a>, off: Def<'a>, mask: u32, align: u32) {
        let indices = SsboStore {
            write_mask: mask,
            align_mul: align,
            ..SsboStore::default()
        };
        // SAFETY: The three definitions belong to the current shader.
        // Mesa copies the checked store indices into the new instruction.
        unsafe { pectin_air_build_store_ssbo(self, value, slot, off, indices) };
    }

    pub(crate) fn store_ssbo(self, value: Def<'a>, slot: Def<'a>, off: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: The validated width fits the Mesa component mask.
        let mask = unsafe { pectin_air_inline_component_mask(value.components()) };
        self.emit_ssbo(value, slot, off, u32::from(mask), align);
        self.writes_memory();
    }

    pub(crate) fn atomic_store_ssbo(self, value: Def<'a>, slot: Def<'a>, off: Def<'a>) {
        self.emit_ssbo(value, slot, off, 1, 4);
    }

    #[cfg(native_unroll_test)]
    pub(super) fn unroll_store(self, value: Def<'a>, zero: Def<'a>) {
        // Leave the write mask at Mesa's default and preserve shader info.
        self.emit_ssbo(value, zero, zero, 0, 4);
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
