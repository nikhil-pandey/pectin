//! Texture operand access from mfcs_tmu.h and compiler_abi.c at 9c054338.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Control-flow list ABI from src/compiler/nir/nir_control_flow.h.
//! Copyright © 2014 Intel Corporation. Author Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{
    Alu, Builder, Def, Key, Pred, Ptr,
    imageblock::{nir_pop_if, nir_push_if},
};
use crate::texture::tmu::{SampleInfo, SampleSources, TextureFields};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_air::compiler::{TextureInstruction, TextureSource};
use pectin_graphics_v3d::compiler::Builder as NirBuilder;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
pub(crate) struct Body([MaybeUninit<u64>; 5]);

#[repr(C)]
struct MesaBuilder {
    cursor: Cursor,
    _controls: MaybeUninit<u64>,
    shader: Ptr,
    implementation: Ptr,
}

const _: () = {
    assert!(size_of::<Body>() == 40 && align_of::<Body>() == 8);
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(size_of::<MesaBuilder>() == 40 && align_of::<MesaBuilder>() == 8);
    assert!(offset_of!(MesaBuilder, cursor) == 0 && offset_of!(MesaBuilder, shader) == 24);
    assert!(offset_of!(MesaBuilder, implementation) == 32);
};

// SAFETY: The AIR adapter checks the builder and texture record offsets.
// V3D and the compiler expose the two packed fields via their native headers.
unsafe extern "C" {
    pub(crate) fn pectin_nir_stage(shader: Ptr) -> i32;
    fn pectin_sample_component(tex: *const TextureInstruction) -> u8;
    pub(crate) safe static pectin_sample_inline_before_impl: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(crate) safe static pectin_sample_inline_after_impl: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(crate) safe static pectin_sample_inline_builder_at:
        unsafe extern "C" fn(Cursor) -> NirBuilder;
    pub(crate) fn nir_cf_extract(body: *mut Body, begin: Cursor, end: Cursor) -> Cursor;
    pub(crate) fn nir_cf_reinsert(body: *mut Body, position: Cursor) -> Cursor;
    pub(crate) safe static pectin_sample_inline_after_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(crate) safe static pectin_sample_inline_before_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(crate) safe static pectin_sample_inline_src_rewrite: unsafe extern "C" fn(Ptr, Def<'_>);
    safe static pectin_sample_inline_imm_zero:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32) -> Option<Def<'a>>;
    safe static pectin_sample_inline_resize_vector:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, u32) -> Option<Def<'a>>;
    safe static pectin_sample_inline_u2uN:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, u32) -> Option<Def<'a>>;
    fn nir_tex_instr_add_src(tex: *mut TextureInstruction, kind: u32, def: Def<'_>);
    fn nir_get_texture_size<'a>(b: Alu<'a>, tex: Ptr) -> Option<Def<'a>>;
    pub(crate) fn nir_def_rewrite_uses(def: Ptr, value: Def<'_>);
    pub(crate) fn nir_instr_remove_v(instr: Ptr);
}

/// # Safety
/// Borrow a live builder at its current insertion position. Keep that
/// position valid until consuming the returned cursor.
pub(crate) unsafe fn builder_cursor(builder: Ptr) -> Cursor {
    // SAFETY: Mesa initializes the cursor at the start of the builder.
    unsafe { (*builder.cast::<MesaBuilder>()).cursor }
}

/// # Safety
/// Hold the compute entry point exclusively. Emit only the guard predicate
/// and its inputs into the temporary empty implementation.
pub(crate) unsafe fn guard_body(
    implementation: Ptr,
    predicate: impl for<'a> FnOnce(Alu<'a>) -> Def<'a>,
) {
    let mut body = MaybeUninit::<Body>::uninit();
    // SAFETY: Keep the extracted control-flow list at one address. Its
    // intrusive links survive through reinsertion. Query the first block
    // again after extraction and the builder cursor again after push_if.
    unsafe {
        nir_cf_extract(
            body.as_mut_ptr(),
            pectin_sample_inline_before_impl(implementation),
            pectin_sample_inline_after_impl(implementation),
        );
        let mut builder =
            pectin_sample_inline_builder_at(pectin_sample_inline_before_impl(implementation));
        let alu = Alu::borrow(&mut builder);
        let condition = predicate(alu);
        nir_push_if(alu.nir, Pred(condition.0, PhantomData));
        let cursor = builder_cursor(alu.nir);
        nir_cf_reinsert(body.as_mut_ptr(), cursor);
        nir_pop_if(alu.nir, core::ptr::null_mut());
        crate::nir_ffi::nir_progress(true, implementation, 0);
    }
}

// compiler_abi.c verifies the field offset and packed tags.
pub(crate) const TEXTURE: u8 = 3;
pub(crate) const INTRINSIC: u8 = 4;

/// # Safety
/// Lend any initialized Mesa instruction.
pub(crate) unsafe fn tag(instr: Ptr) -> u8 {
    // SAFETY: Every instruction begins with the common header.
    unsafe { *instr.cast::<u8>().add(24) }
}

impl<'a> Alu<'a> {
    pub(crate) fn unsigned(self, value: Def<'a>, bits: u32) -> Def<'a> {
        assert!(matches!(bits, 8 | 16 | 32 | 64));
        // SAFETY: The input belongs to this shader and the destination
        // width selects one of Mesa's defined unsigned conversions.
        unsafe { pectin_sample_inline_u2uN(self, value, bits) }.expect("unsigned conversion")
    }

    /// # Safety
    /// The implementation and its shader must stay live while borrowed.
    pub(crate) unsafe fn borrow(builder: &'a mut NirBuilder) -> Self {
        Self {
            nir: (builder as *mut NirBuilder).cast(),
            shader: PhantomData,
        }
    }

    pub(crate) fn shader_ptr(self) -> Ptr {
        // SAFETY: This builder borrows its active shader for the whole pass.
        unsafe { (*self.nir.cast::<MesaBuilder>()).shader }
    }

    pub(super) fn is_compute(self) -> bool {
        // SAFETY: The shader retains the checked Mesa stage field.
        unsafe { pectin_nir_stage(self.shader_ptr()) == 5 }
    }

    pub(super) fn implementation(self) -> Ptr {
        // SAFETY: The current function owns the stationary builder.
        unsafe { (*self.nir.cast::<MesaBuilder>()).implementation }
    }

    /// # Safety
    /// The instruction must still be linked in this builder's shader.
    pub(crate) unsafe fn before(self, instr: Ptr) {
        // SAFETY: The cursor targets the live instruction supplied by the caller.
        unsafe {
            (*self.nir.cast::<MesaBuilder>()).cursor = pectin_sample_inline_before_instr(instr)
        };
    }

    /// # Safety
    /// Retain the linked instruction in the builder's live function.
    pub(crate) unsafe fn after(self, instr: Ptr) {
        // SAFETY: The point-coordinate rewrite keeps its original load.
        unsafe {
            (*self.nir.cast::<MesaBuilder>()).cursor = pectin_sample_inline_after_instr(instr)
        };
    }
}

// The constructor binds these private accesses to one live texture. Avoid
// borrowing its links while Mesa inserts new instructions into this block.
#[derive(Clone, Copy)]
pub(crate) struct Texture<'a>(*mut TextureInstruction, super::Shader<'a>);

impl<'a> Texture<'a> {
    /// # Safety
    /// Supply a live linked or detached texture whose initialized source
    /// records belong to this shader through the last lookup.
    pub(crate) unsafe fn new(tex: Ptr) -> Self {
        Self(tex.cast(), PhantomData)
    }

    // Re-read the source array on every lookup. Adding a LOD can relocate it.
    fn source(self, kind: u32) -> Option<*mut TextureSource> {
        // SAFETY: Mesa maintains the count and initialized prefix. No edit
        // can run during this lookup. The result is consumed immediately.
        unsafe {
            (0..(*self.0).source_count).find_map(|index| {
                let entry = (*self.0).sources.add(index as usize);
                ((*entry).kind == kind).then_some(entry)
            })
        }
    }

    pub(super) fn operand(self, kind: u32) -> Option<Def<'a>> {
        let entry = self.source(kind)?;
        // SAFETY: The definition outlives the potentially movable source.
        let raw = unsafe { (*entry).value };
        NonNull::new(raw).map(|value| Def(value, PhantomData))
    }

    fn sample_info(self) -> SampleInfo {
        // SAFETY: The compiler reads only the initialized texture fields.
        unsafe {
            SampleInfo {
                opcode: (*self.0).opcode,
                dimension: (*self.0).dimension,
                array: (*self.0).array,
                shadow: (*self.0).shadow,
            }
        }
    }

    // Queries and raw fetches have no sampler operand. The resource scan
    // asks for its address here, then reads it only for a sampling operation.
    pub(crate) fn binding(self) -> (u32, u32, *const u32) {
        // SAFETY: The shader owns this linked instruction during the scan.
        unsafe {
            (
                (*self.0).opcode,
                (*self.0).texture,
                &raw const (*self.0).sampler,
            )
        }
    }

    pub(crate) fn fields(self) -> TextureFields {
        // SAFETY: The read-only scan or the current visit retains all fields.
        unsafe {
            TextureFields {
                texture: (*self.0).texture,
                sampler: (*self.0).sampler,
                result: (*self.0).destination.into(),
                sample: self.sample_info(),
                offset: self.source(3).is_some(),
                minimum: self.source(6).is_some(),
            }
        }
    }

    /// # Safety
    /// The linked instruction must have an initialized destination.
    pub(super) unsafe fn destination(self) -> Def<'a> {
        // SAFETY: The definition occupies the checked embedded field.
        let def = unsafe { &raw mut (*self.0).definition };
        Def(NonNull::new(def.cast()).unwrap(), PhantomData)
    }

    /// # Safety
    /// The selected operand must be live and linked in the current shader.
    pub(super) unsafe fn rewrite(self, lod: bool, value: Def<'a>) {
        let entry = self
            .source(if lod { 5 } else { 0 })
            .expect("missing texture source");
        // SAFETY: The entry begins with its nir_src. Mesa updates all links.
        unsafe { pectin_sample_inline_src_rewrite(entry.cast(), value) }
    }
}

impl<'a> Alu<'a> {
    /// # Safety
    /// Keep the linked instruction private to this builder until the last
    /// rewrite. Its coordinate and optional explicit LOD must be initialized.
    pub(super) unsafe fn bind_texture(
        self,
        tex: Ptr,
        unit: u8,
        rect: bool,
        xy: Option<Def<'a>>,
        zero: Option<Def<'a>>,
        quantize: bool,
    ) -> Option<Def<'a>> {
        // SAFETY: All operands belong to the selected linked texture. Only
        // the instruction survives add_src. Refresh its LOD after insertion.
        unsafe {
            let texture = Texture::new(tex);
            let t = texture.0;
            if let Some(xy) = xy {
                texture.rewrite(false, xy);
            }
            if rect {
                (*t).dimension = 4;
                (*t).coordinates = 2;
            }
            if let Some(zero) = zero {
                nir_tex_instr_add_src(t, 5, zero);
                (*t).opcode = 2;
            }
            (*t).sampler = unit.into();
            (*t).texture = unit.into();
            if (*t).opcode == 4 {
                (*t).backend_flags = unit.into();
            }
            let lod = if (*t).opcode == 2 {
                texture.operand(5)
            } else {
                None
            };
            if quantize && lod.is_some() {
                self.before(tex);
            }
            lod
        }
    }

    /// # Safety
    /// Supply the live texture after binding. Restore the same insertion
    /// point before the caller edits its coordinates.
    pub(super) unsafe fn texture_size(self, tex: Ptr) -> Option<Def<'a>> {
        // SAFETY: The query does not unlink the texture.
        unsafe {
            let value = nir_get_texture_size(self, tex);
            self.before(tex);
            value
        }
    }

    /// # Safety
    /// The active texture must be linked with an initialized destination.
    /// A successful replacement consumes the instruction.
    pub(super) unsafe fn replace_texture(
        self,
        tex: Ptr,
        value: Option<Def<'a>>,
        resize: bool,
    ) -> bool {
        // SAFETY: The old definition and all sources remain live until the
        // single removal. Zero, resize and conversion use its declared shape.
        unsafe {
            let (width, bits) = Texture::new(tex).destination().shape();
            let Some(mut value) =
                value.or_else(|| pectin_sample_inline_imm_zero(self, width.into(), bits.into()))
            else {
                return false;
            };
            if resize && value.shape().0 != width {
                value = pectin_sample_inline_resize_vector(self, value, width.into())
                    .expect("texture vector resize");
            }
            if value.shape().1 != bits {
                value = pectin_sample_inline_u2uN(self, value, bits.into())
                    .expect("texture component resize");
            }
            remove(tex, Some(value));
        }
        true
    }
}

impl<'a> Builder<'a> {
    /// # Safety
    /// Supply a live linked or detached texture with initialized source
    /// records belonging to this shader, unchanged until sampling completes.
    pub(super) unsafe fn sample(self, instruction: Ptr, key: Key, coord: Def<'a>) -> Def<'a> {
        // SAFETY: The caller retains the texture and all its source records.
        let tex = unsafe { Texture::new(instruction) };
        let info = tex.sample_info();
        let read = |kind| tex.operand(kind);
        info.lower(self, key, coord, |comparison, level, bias| {
            let offset = read(3);
            SampleSources {
                offset,
                comparison: comparison.then(|| read(2)).flatten(),
                lod: level.then(|| read(5)).flatten(),
                bias: bias.then(|| read(4)).flatten(),
                minimum: read(6),
                coord_components: if info.array {
                    // SAFETY: Array samples have an initialized coordinate count.
                    unsafe { (*tex.0).coordinates as u8 }
                } else {
                    0
                },
                // SAFETY: This texture has not been replaced.
                component: unsafe { pectin_sample_component(tex.0) },
                offset_channels: offset.map_or(0, |def| def.shape().0),
                // SAFETY: The borrowed shader retains the packed stage tag.
                fragment: unsafe { pectin_nir_stage(self.shader_ptr()) == 4 },
            }
        })
    }
}

/// # Safety
/// Supply an instruction and its replacement or an image store with
/// no result. The caller relinquishes this instruction after removal.
pub(crate) unsafe fn remove(instruction: Ptr, result: Option<Def<'_>>) {
    // SAFETY: Both texture and intrinsic definitions begin at byte 32.
    // Stores have no definition. Mesa unlinks the instruction once.
    unsafe {
        if let Some(value) = result {
            nir_def_rewrite_uses(instruction.byte_add(32), value);
        }
        nir_instr_remove_v(instruction);
    }
}
