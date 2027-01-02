//! Shader-local NIR builders for the Metal compiler.
#![allow(
    unsafe_code,
    reason = "Synchronous calls into Mesa's inline NIR builders"
)]

#[cfg(any(native_coarsen_test, native_texture_test, native_variant_test))]
pub(crate) mod fixture;
pub(crate) mod imageblock;
pub(crate) mod lower;
mod primitives;

use crate::pass::params;
use crate::texture::{Key, format::Format, tmu::SampleSources};
use core::cell::Cell;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::offset_of;
use core::ptr::NonNull;

type Ptr = *mut c_void;
type Shader<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

// A definition belongs to one shader. Distinguish one-bit predicates from
// scalar/vector operands. Texture arithmetic uses 32-bit components. Point
// coordinate loads retain their input width. Option lets us check for null
// sources and Mesa results before using a definition.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(NonNull<c_void>, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(NonNull<c_void>, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Alu<'a> {
    pub(crate) nir: Ptr,
    shader: Shader<'a>,
}

// Render attributes need only arithmetic and the parameter block. Texture
// operations also need the stage's binding bases, format and mip table.
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    alu: Alu<'a>,
    pub(crate) memory_base: u32,
    format: Option<&'a Format>,
    slot: u32,
    pub(crate) parameter_base: u32,
    pub(crate) swizzle: u32,
    mip_slot_base: u32,
    pub(crate) render: bool,
    mip_used: Option<&'a Cell<u32>>,
}

impl<'a> core::ops::Deref for Builder<'a> {
    type Target = Alu<'a>;

    fn deref(&self) -> &Self::Target {
        &self.alu
    }
}

impl<'a> Alu<'a> {
    pub(crate) fn bc(
        self,
        kind: u32,
        signed: bool,
        block: Def<'a>,
        x: Def<'a>,
        y: Def<'a>,
    ) -> Def<'a> {
        // SAFETY: The sampler lends the builder and all three operands from
        // this shader. Texture coordinates were reduced to the current block.
        let result = unsafe {
            pectin_graphics_air::compiler::block_texel(
                self.nir,
                kind,
                signed,
                block.0.as_ptr(),
                x.0.as_ptr(),
                y.0.as_ptr(),
            )
        };
        Def(
            NonNull::new(result).expect("Mesa returned null for bc"),
            PhantomData,
        )
    }
}

const _: () = {
    assert!(size_of::<Option<Def>>() == 8 && size_of::<Option<Pred>>() == 8);
    assert!(size_of::<Alu>() == 8 && align_of::<Alu>() == 8);
    assert!(offset_of!(Alu, nir) == 0);
};

impl<'a> Builder<'a> {
    pub(crate) fn bound_format(self) -> Option<&'a Format> {
        self.format
    }

    pub(crate) fn format(self) -> &'a Format {
        self.format.expect("only texture queries can lack a format")
    }

    pub(crate) fn slot(self) -> u32 {
        self.slot
    }

    pub(crate) fn render_mip_offset(self) -> Option<u32> {
        if !self.render {
            return None;
        }
        params::render_mip_offset(self.mip_slot_base, self.slot, self.mip_used?)
    }

    pub(crate) fn when(self, condition: Pred<'a>, body: impl FnOnce()) {
        // SAFETY: The condition is a one-bit predicate in this shader. The
        // only safe interface for nesting another branch also closes it.
        let branch = unsafe { imageblock::nir_push_if(self.nir, condition) };
        assert!(!branch.is_null());
        body();
        // SAFETY: Close the matching branch on the same builder.
        unsafe { imageblock::nir_pop_if(self.nir, branch) }
    }
}

type SampleReader<'a> = unsafe extern "C" fn(Ptr, Ptr, bool, bool, bool) -> SampleSources<'a>;
