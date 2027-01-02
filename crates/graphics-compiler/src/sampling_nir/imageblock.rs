//! Imageblock loads and pixel loops from mfcs_imageblock.h at f7c43834.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{
    Alu, Builder, Def, Pred, Ptr, lower::Inputs, primitives::pectin_sample_inline_intrinsic_access,
};
use crate::coarsen::hoist;
use crate::coarsen_ffi::hoist::Scalar;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::ptr::null_mut;

#[repr(C)]
struct Barrier {
    _reserved: i32,
    execution: u32,
    memory: u32,
    semantics: u32,
    modes: u32,
}

const _: () = {
    assert!(size_of::<Barrier>() == 20 && align_of::<Barrier>() == 4);
    assert!(offset_of!(Barrier, _reserved) == 0 && offset_of!(Barrier, execution) == 4);
    assert!(offset_of!(Barrier, memory) == 8 && offset_of!(Barrier, semantics) == 12);
    assert!(offset_of!(Barrier, modes) == 16);
};

#[repr(C)]
struct SharedIndices {
    _reserved: i32,
    base: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
}

#[repr(C)]
struct SharedStore {
    _reserved: i32,
    base: i32,
    access: u32,
    mask: u32,
    align_mul: u32,
    align_offset: u32,
}

#[repr(u32)]
pub(crate) enum Jump {
    #[cfg(native_texture_test)]
    Return = 0,
    Break = 3,
}

// SAFETY: compiler_abi.c verifies the live builder and indices, and exposes
// Mesa's inline operations. Only the address of the GLSL singleton is used.
unsafe extern "C" {
    static glsl_type_builtin_uint: u8;
    fn nir_local_variable_create(
        implementation: Ptr,
        ty: *const c_void,
        name: *const c_char,
    ) -> Ptr;
    pub(crate) fn nir_push_loop(b: Ptr) -> Ptr;
    pub(crate) fn nir_pop_loop(b: Ptr, node: Ptr);
    pub(crate) fn nir_push_if(b: Ptr, condition: Pred<'_>) -> Ptr;
    pub(crate) fn nir_pop_if(b: Ptr, node: Ptr);
    safe static pectin_ib_load_local_invocation_index:
        unsafe extern "C" fn(Ptr) -> Option<core::ptr::NonNull<c_void>>;
    safe static pectin_ib_load:
        for<'a> unsafe extern "C" fn(Ptr, u32, u32, Def<'a>, SharedIndices) -> Option<Def<'a>>;
    safe static pectin_ib_f2f32: for<'a> unsafe extern "C" fn(Ptr, Def<'a>) -> Option<Def<'a>>;
    safe static pectin_ib_u2u32: for<'a> unsafe extern "C" fn(Ptr, Def<'a>) -> Option<Def<'a>>;
    safe static pectin_ib_pad_vec4: for<'a> unsafe extern "C" fn(Ptr, Def<'a>) -> Option<Def<'a>>;
    safe static pectin_ib_store_var: unsafe extern "C" fn(Ptr, Ptr, Def<'_>, u32);
    safe static pectin_ib_load_var:
        unsafe extern "C" fn(Ptr, Ptr) -> Option<core::ptr::NonNull<c_void>>;
    safe static pectin_store_shared:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, Def<'a>, SharedStore) -> Ptr;
    safe static pectin_shared_barrier: unsafe extern "C" fn(Alu<'_>, Barrier) -> Ptr;
    safe static pectin_sample_inline_intrinsic_set_access: unsafe extern "C" fn(Ptr, u32);
    safe static pectin_sample_inline_intrinsic_format: unsafe extern "C" fn(Ptr) -> u32;
    pub(crate) safe static pectin_ib_jump: unsafe extern "C" fn(Ptr, Jump);
}

impl Inputs<'_> {
    pub(crate) fn subpass_format(&self) -> u32 {
        assert!(self.is_flush());
        // SAFETY: An image store owns a generated format index.
        unsafe { pectin_sample_inline_intrinsic_format(self.raw()) }
    }

    /// # Safety
    /// Hold this subpass store exclusively, after any guard removal.
    pub(crate) unsafe fn mark_coherent(&self) {
        assert!(self.is_flush());
        // SAFETY: The original access bits remain valid for the same store.
        unsafe {
            let access = pectin_sample_inline_intrinsic_access(self.raw());
            pectin_sample_inline_intrinsic_set_access(self.raw(), access | 1);
        }
    }
}

impl<'a> Alu<'a> {
    /// # Safety
    /// Borrow the active workgroup cursor for this shader. Finish emitting
    /// all instructions before another operation changes its position.
    pub(crate) unsafe fn workgroup(nir: Ptr) -> Self {
        Self {
            nir,
            shader: core::marker::PhantomData,
        }
    }

    pub(crate) fn nonzero(self, value: Def<'a>) -> Def<'a> {
        Def(self.ine_imm(value, 0).0, core::marker::PhantomData)
    }

    pub(crate) fn imageblock_store(self, sources: [Def<'a>; 5], format: u32, coherent: bool) {
        // SAFETY: The five inputs belong to this compute shader. Mesa
        // treats the subpass store as an image with unsigned 32-bit sources.
        unsafe {
            pectin_graphics_air::compiler::image_store(
                self.nir,
                sources.map(|x| x.0.as_ptr()),
                9,
                false,
                format,
                36,
                coherent,
            );
        }
    }

    pub(crate) fn shared_barrier(self, synchronize: bool) {
        const WORKGROUP: u32 = 4;
        let barrier = Barrier {
            _reserved: 0,
            execution: if synchronize { WORKGROUP } else { 0 },
            memory: WORKGROUP,
            semantics: 3,   // NIR_MEMORY_ACQ_REL
            modes: 1 << 24, // nir_var_mem_shared
        };
        // SAFETY: The caller holds a live compute shader at this cursor.
        unsafe { pectin_shared_barrier(self, barrier) };
    }
}

// A writable uint local whose storage belongs to the active compute shader.
pub(crate) struct Counter<'a> {
    builder: Alu<'a>,
    variable: Ptr,
}

impl<'a> Counter<'a> {
    pub(crate) fn store(&self, value: Def<'a>) {
        // SAFETY: The local and scalar value belong to this shader. Write lane zero.
        unsafe { pectin_ib_store_var(self.builder.nir, self.variable, value, 1) };
    }

    pub(crate) fn load(&self) -> Def<'a> {
        // SAFETY: The builder created this variable in the active implementation.
        let raw = unsafe { pectin_ib_load_var(self.builder.nir, self.variable) }
            .expect("Mesa could not begin the imageblock loop");
        Def(raw, core::marker::PhantomData)
    }
}

impl<'a> Alu<'a> {
    pub(crate) fn counter(self, name: &CStr) -> Counter<'a> {
        // SAFETY: Mesa copies the name and owns the local through shader teardown.
        let variable = unsafe {
            let implementation = self.implementation();
            nir_local_variable_create(
                implementation,
                (&raw const glsl_type_builtin_uint).cast(),
                name.as_ptr(),
            )
        };
        assert!(
            !variable.is_null(),
            "Mesa could not begin the imageblock loop"
        );
        Counter {
            builder: self,
            variable,
        }
    }

    #[cfg(any(native_coarsen_test, native_variant_test))]
    pub(super) fn local_array(self, count: u32) -> Ptr {
        // SAFETY: compiler/glsl_types.h declares a borrowed type singleton.
        unsafe extern "C" {
            fn glsl_array_type(element: *const c_void, count: u32, stride: u32) -> *const c_void;
        }
        // SAFETY: The compute fixture owns the GLSL type table. The array
        // belongs to the same implementation as its indexing instructions.
        let array = unsafe {
            let ty = glsl_array_type((&raw const glsl_type_builtin_uint).cast(), count, 0);
            nir_local_variable_create(self.implementation(), ty, c"array".as_ptr())
        };
        assert!(!array.is_null());
        array
    }

    pub(crate) fn store_shared(
        self,
        value: Def<'a>,
        address: Def<'a>,
        base: i32,
        align_mul: u32,
        align_offset: u32,
        mask: u32,
    ) {
        assert!(align_mul.is_power_of_two() && align_offset < align_mul);
        let indices = SharedStore {
            _reserved: 0,
            base,
            access: 0,
            mask,
            align_mul,
            align_offset,
        };
        // SAFETY: Both operands belong to the current compute shader.
        unsafe { pectin_store_shared(self, value, address, indices) };
    }

    pub(crate) fn load_shared(
        self,
        count: u32,
        bits: u32,
        address: Def<'a>,
        base: i32,
        align_mul: u32,
        align_offset: u32,
    ) -> Def<'a> {
        assert!((1..=4).contains(&count) && matches!(bits, 16 | 32));
        assert!(align_mul.is_power_of_two() && align_offset < align_mul);
        let indices = SharedIndices {
            _reserved: 0,
            base,
            access: 0,
            align_mul,
            align_offset,
        };
        // SAFETY: Retain the raw lane widths, base and alignment.
        unsafe { pectin_ib_load(self.nir, count, bits, address, indices) }
            .expect("Mesa returned null for shared load")
    }

    pub(super) fn widen(self, value: Def<'a>, float: bool) -> Def<'a> {
        let convert = if float {
            pectin_ib_f2f32
        } else {
            pectin_ib_u2u32
        };
        // SAFETY: The narrower definition belongs to this builder's shader.
        unsafe { convert(self.nir, value) }.expect("Mesa returned null widening a texel")
    }

    pub(crate) fn local_index(self) -> Def<'a> {
        // SAFETY: The imageblock builder or fixture is emitting a compute shader.
        let index = unsafe { pectin_ib_load_local_invocation_index(self.nir) }
            .expect("Mesa returned null for the local invocation index");
        Def(index, core::marker::PhantomData)
    }
}

pub(crate) struct Input<'a> {
    alu: Alu<'a>,
    pub(crate) dst_size: Def<'a>,
    pub(crate) member: Def<'a>,
    pub(crate) origin: Def<'a>,
    pub(crate) lod: Def<'a>,
    pub(crate) format: u32,
    pub(crate) physical: u32,
    pub(crate) width: u32,
    pub(crate) base: u32,
    pub(crate) pixel_bytes: u32,
    pub(crate) coherent: bool,
}

const _: () = {
    assert!(size_of::<SharedIndices>() == 20 && align_of::<SharedIndices>() == 4);
    assert!(offset_of!(SharedIndices, _reserved) == 0 && offset_of!(SharedIndices, base) == 4);
    assert!(offset_of!(SharedIndices, access) == 8 && offset_of!(SharedIndices, align_mul) == 12);
    assert!(offset_of!(SharedIndices, align_offset) == 16);
    assert!(size_of::<SharedStore>() == 24 && align_of::<SharedStore>() == 4);
    assert!(offset_of!(SharedStore, _reserved) == 0 && offset_of!(SharedStore, base) == 4);
    assert!(offset_of!(SharedStore, access) == 8 && offset_of!(SharedStore, mask) == 12);
    assert!(
        offset_of!(SharedStore, align_mul) == 16 && offset_of!(SharedStore, align_offset) == 20
    );
    assert!(size_of::<Jump>() == 4);
};

// Bind the selected format through the same table as ordinary texture stores.
pub(crate) struct Flush<'a> {
    pub(crate) builder: Builder<'a>,
    input: Input<'a>,
}

impl<'a> Input<'a> {
    /// # Safety
    /// Supply an original imageblock store with five linked sources. Keep
    /// the private shader and builder live and exclusive until emission ends.
    pub(crate) unsafe fn from_store(
        alu: Alu<'a>,
        store: Inputs<'a>,
        physical: u32,
        width: u32,
        info: &pectin_graphics_air::compiler::Info,
    ) -> Self {
        const COHERENT: u32 = 1;
        let instr = store.raw();
        // SAFETY: This store owns the generated format and access indices.
        // The same immutable scalar reader serves hoisting and slice stores.
        unsafe {
            alu.before(instr);
            Self {
                alu,
                dst_size: store.value(1),
                member: store.value(2),
                origin: store.value(3),
                lod: store.value(4),
                format: store.subpass_format(),
                physical,
                width,
                base: info.imageblock_shared_base(),
                pixel_bytes: info.imageblock_pixel_bytes(),
                coherent: pectin_sample_inline_intrinsic_access(instr) & COHERENT != 0,
            }
        }
    }

    pub(crate) fn bind(
        self,
        ctx: &'a super::lower::Lower<'a>,
        slot: u32,
        format: &'a super::Format,
    ) -> Flush<'a> {
        Flush {
            builder: ctx.bind_format(self.alu, slot, Some(format)),
            input: self,
        }
    }
}

impl<'a> core::ops::Deref for Flush<'a> {
    type Target = Input<'a>;

    fn deref(&self) -> &Self::Target {
        &self.input
    }
}

impl<'a> Flush<'a> {
    pub(crate) fn constant(&self, value: Def<'a>, channel: u32) -> Option<u32> {
        hoist::constant(value, channel, 0, |def, channel| {
            // SAFETY: The shader and all mixed-width producers remain live
            // and unchanged through this read-only walk.
            unsafe { Scalar::new(def, channel).step() }
        })
    }

    pub(crate) fn invocation(&self) -> Def<'a> {
        self.builder.local_index()
    }

    pub(crate) fn udiv(&self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        self.builder.udiv(x, y)
    }

    pub(crate) fn shared(
        &self,
        offset: Def<'a>,
        count: u32,
        bits: u32,
        align: u32,
        float: bool,
        pad: bool,
    ) -> Def<'a> {
        assert!((1..=4).contains(&count));
        assert!(matches!(bits, 16 | 32) && matches!(align, 4 | 8));
        let b = self.builder.nir;
        let indices = SharedIndices {
            _reserved: 0,
            base: 0,
            access: 0,
            align_mul: align,
            align_offset: 0,
        };
        // SAFETY: The offset belongs to this shader. Use the checked width
        // and alignment and widen 16-bit lanes before exposing the result.
        let v = unsafe {
            let value = pectin_ib_load(b, count, bits, offset, indices)
                .expect("Mesa returned null for the imageblock load");
            if bits == 32 {
                value
            } else {
                self.builder.widen(value, float)
            }
        };
        if !pad {
            return v;
        }
        // SAFETY: The definition has the checked count of 1..=4 components.
        unsafe { pectin_ib_pad_vec4(b, v) }.expect("Mesa returned null for pad_vec4")
    }

    pub(crate) fn pixel_loop(
        &self,
        start: Def<'a>,
        total: Def<'a>,
        step: u32,
        body: impl FnOnce(Def<'a>),
    ) {
        let b = self.builder;
        let counter = b.counter(c"ib_i");
        counter.store(start);
        // SAFETY: This builder opens a loop whose scalar unsigned termination
        // check and conditional break precede the first body instruction.
        let i = unsafe {
            nir_push_loop(b.nir);
            let i = counter.load();
            nir_push_if(b.nir, b.unsigned_ge(i, total));
            pectin_ib_jump(b.nir, Jump::Break);
            nir_pop_if(b.nir, null_mut());
            i
        };
        body(i);
        let next = b.iadd_imm(i, step as i32 as u64);
        counter.store(next);
        // SAFETY: Body emission closed every nested construct.
        unsafe { nir_pop_loop(b.nir, null_mut()) };
    }
}

#[cfg(native_texture_test)]
impl<'a> Flush<'a> {
    pub(crate) fn reference_constant(&self, def: Def<'a>, channel: u32) -> Option<u32> {
        // SAFETY: The store and its producers stay linked and unchanged
        // throughout this read-only walk of the selected component.
        unsafe { Scalar::new(def, channel).fixture_constant(0) }
    }
}
