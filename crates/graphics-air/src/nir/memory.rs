//! Lifetime-bound access to the translator's private arrays, memory builders
//! and AIR addresses. The builder owns every dereference and definition.
//! Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{
    Builder, Def,
    builder::ShaderPrefix,
    interface::{Instruction, pectin_air_inline_build_deref_var, pectin_air_inline_store_deref},
    math::pectin_air_inline_component_mask,
};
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

inline! {
    load_word => load_deref(word: Word<'a>) -> Def;
}

alu! { nir_build_alu2,
    pack_64_2x32_split(x: Def<'a>, y: Def<'a>) -> Def where assert!(x.bits() == 32 && y.bits() == 32);
}

indices!(UboLoad, 24, access: u32 => 4, align_mul: u32 => 8, align_offset: u32 => 12,
    range_base: u32 => 16, range: u32 => 20);
indices!(SsboLoad, 20, access: u32 => 4, align_mul: u32 => 8, align_offset: u32 => 12, offset_shift: u32 => 16);
indices!(SharedLoad, 20, base: i32 => 4, access: u32 => 8, align_mul: u32 => 12, align_offset: u32 => 16);
indices!(GlobalLoad, 16, access: u32 => 4, align_mul: u32 => 8, align_offset: u32 => 12);
indices!(SsboStore, 24, write_mask: u32 => 4, access: u32 => 8, align_mul: u32 => 12,
    align_offset: u32 => 16, offset_shift: u32 => 20);
indices!(SharedStore, 24, base: i32 => 4, access: u32 => 8, write_mask: u32 => 12,
    align_mul: u32 => 16, align_offset: u32 => 20);
indices!(GlobalStore, 20, write_mask: u32 => 4, access: u32 => 8, align_mul: u32 => 12, align_offset: u32 => 16);

// SAFETY: Matches air_math_abi.c. Definitions and dereferences are borrowed
// synchronously, and each store appends an instruction in the same shader.
unsafe extern "C" {
    safe static pectin_air_inline_channels:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, u16) -> Def<'a>;
    safe static pectin_air_build_load_ubo:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, u32, Def<'a>, Def<'a>, UboLoad) -> Def<'a>;
    safe static pectin_air_build_load_ssbo:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, u32, Def<'a>, Def<'a>, SsboLoad) -> Def<'a>;
    safe static pectin_air_build_load_shared:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, u32, Def<'a>, SharedLoad) -> Def<'a>;
    safe static pectin_air_build_load_global_2x32:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, u32, Def<'a>, GlobalLoad) -> Def<'a>;
    safe static pectin_air_inline_build_deref_array:
        for<'a> unsafe extern "C" fn(Builder<'a>, *mut Instruction, Def<'a>) -> Word<'a>;
    safe static pectin_air_build_store_ssbo: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        SsboStore,
    ) -> *mut c_void;
    safe static pectin_air_build_store_shared:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, Def<'a>, SharedStore) -> *mut c_void;
    safe static pectin_air_build_store_global_2x32:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, Def<'a>, GlobalStore) -> *mut c_void;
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
        unsafe { (*self.shader_ptr().cast::<ShaderPrefix>()).stage == 5 }
    }

    pub(crate) fn load_ubo(
        self,
        index: Def<'a>,
        off: Def<'a>,
        n: u32,
        bits: u32,
        align: u32,
    ) -> Def<'a> {
        assert!(valid(n, bits, align));
        let indices = UboLoad {
            align_mul: align,
            range: u32::MAX,
            ..UboLoad::default()
        };
        // SAFETY: Both sources use this shader. The range starts at zero.
        let value = unsafe { pectin_air_build_load_ubo(self, n, bits, index, off, indices) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn load_ssbo(
        self,
        index: Def<'a>,
        off: Def<'a>,
        n: u32,
        bits: u32,
        align: u32,
    ) -> Def<'a> {
        assert!(valid(n, bits, align));
        let indices = SsboLoad {
            align_mul: align,
            ..SsboLoad::default()
        };
        // SAFETY: Mesa borrows two live sources and copies the alignment.
        let value = unsafe { pectin_air_build_load_ssbo(self, n, bits, index, off, indices) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn load_shared(self, off: Def<'a>, n: u32, bits: u32, align: u32) -> Def<'a> {
        assert!(valid(n, bits, align));
        let indices = SharedLoad {
            align_mul: align,
            ..SharedLoad::default()
        };
        // SAFETY: The current shader owns the offset and destination.
        let value = unsafe { pectin_air_build_load_shared(self, n, bits, off, indices) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn load_global(self, addr: Def<'a>, n: u32, bits: u32, align: u32) -> Def<'a> {
        assert!(valid(n, bits, align) || (bits == 1 && valid(n, 8, align)));
        let indices = GlobalLoad {
            align_mul: align,
            ..GlobalLoad::default()
        };
        // SAFETY: The address belongs to this shader. Global loads also
        // admit a one-bit destination with byte alignment.
        let value = unsafe { pectin_air_build_load_global_2x32(self, n, bits, addr, indices) };
        assert!(!value.0.is_null());
        value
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
        unsafe {
            let indices = SharedStore {
                align_mul: align,
                write_mask: u32::from(pectin_air_inline_component_mask(value.components())),
                ..SharedStore::default()
            };
            pectin_air_build_store_shared(self, value, off, indices);
        }
    }

    pub(crate) fn store_global(self, value: Def<'a>, addr: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe {
            let indices = GlobalStore {
                align_mul: align,
                write_mask: u32::from(pectin_air_inline_component_mask(value.components())),
                ..GlobalStore::default()
            };
            pectin_air_build_store_global_2x32(self, value, addr, indices);
        }
        self.writes_memory();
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
