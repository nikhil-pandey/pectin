//! Resource loads from graphics/compositor/color_nir.h at a7a38fee.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Def, Ptr, require};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};

// Mesa passes its generated intrinsic indices by value.
#[repr(C)]
struct Uniform {
    _reserved: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    range_base: u32,
    range: u32,
}

#[repr(C)]
struct Tile {
    _reserved: i32,
    base: i32,
    component: u32,
}

// The inline constructor owns the internal links and padding of a source.
#[repr(C)]
struct Source([MaybeUninit<u64>; 5]);

#[repr(C)]
struct Texture {
    instruction: [MaybeUninit<u64>; 4],
    definition: [MaybeUninit<u64>; 3],
    dimension: u32,
    destination: u8,
    opcode: u32,
    sources: *mut Source,
    source_count: u32,
    coordinates: u32,
    _tail: [MaybeUninit<u64>; 6],
}

const _: () = {
    assert!(size_of::<Uniform>() == 24 && align_of::<Uniform>() == 4);
    assert!(offset_of!(Uniform, _reserved) == 0 && offset_of!(Uniform, access) == 4);
    assert!(offset_of!(Uniform, align_mul) == 8 && offset_of!(Uniform, align_offset) == 12);
    assert!(offset_of!(Uniform, range_base) == 16 && offset_of!(Uniform, range) == 20);
    assert!(size_of::<Tile>() == 12 && align_of::<Tile>() == 4);
    assert!(offset_of!(Tile, _reserved) == 0 && offset_of!(Tile, base) == 4);
    assert!(offset_of!(Tile, component) == 8);
    assert!(size_of::<Source>() == 40 && align_of::<Source>() == 8);
    assert!(size_of::<Texture>() == 136 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, instruction) == 0 && offset_of!(Texture, definition) == 32);
    assert!(offset_of!(Texture, dimension) == 56 && offset_of!(Texture, destination) == 60);
    assert!(offset_of!(Texture, opcode) == 64 && offset_of!(Texture, sources) == 72);
    assert!(offset_of!(Texture, coordinates) == 84);
};

// SAFETY: compositor_abi.c checks the generated indices, texture record,
// source storage and enum values against the active Mesa headers.
unsafe extern "C" {
    safe static pectin_color_inline_ubo:
        unsafe extern "C" fn(Ptr, u32, u32, Ptr, Ptr, Uniform) -> Ptr;
    safe static pectin_color_inline_tlb: unsafe extern "C" fn(Ptr, u32, u32, Ptr, Tile) -> Ptr;
    safe static pectin_color_source: unsafe extern "C" fn(u32, Ptr) -> Source;
    fn nir_tex_instr_create(shader: Ptr, sources: u32) -> *mut Texture;
    fn nir_def_init(instr: Ptr, def: Ptr, components: u32, bits: u32);
    fn nir_builder_instr_insert(b: Ptr, instr: Ptr);
}

impl<'a> Builder<'a> {
    fn uniform(self, n: u32, index: i32, offset: Def<'a>) -> Def<'a> {
        let slot = self.imm_int(index);
        let indices = Uniform {
            _reserved: 0,
            access: 0,
            align_mul: 4,
            align_offset: 0,
            range_base: 0,
            range: u32::MAX,
        };
        // SAFETY: Callers checked the width and scalar address. Each load
        // reads one to four word-aligned components from a bound UBO.
        let result = unsafe { pectin_color_inline_ubo(self.nir, n, 32, slot.0, offset.0, indices) };
        assert!(!result.is_null());
        Def(result, PhantomData)
    }

    pub(crate) fn param(self, n: u32, offset: u32) -> Def<'a> {
        require((1..=4).contains(&n));
        self.uniform(n, 1, self.imm_int(offset as i32))
    }

    pub(crate) fn indexed_param(self, n: u32, offset: Def<'a>) -> Def<'a> {
        require((1..=4).contains(&n) && offset.shape().0 == 1);
        self.uniform(n, 1, offset)
    }

    pub(crate) fn texture_load(self, slot: u32, n: u32, offset: Def<'a>) -> Def<'a> {
        require(slot <= 1 && (1..=4).contains(&n) && offset.shape().0 == 1);
        self.uniform(n, 2 + slot as i32, offset)
    }

    pub(crate) fn tlb_color(self, target: u32, component: u32) -> Def<'a> {
        require(target <= 1 && component <= 3);
        let slot = self.imm_int(target as i32);
        let indices = Tile {
            _reserved: 0,
            base: 0,
            component,
        };
        // SAFETY: Both the render target and scalar color channel are bounded.
        let result = unsafe { pectin_color_inline_tlb(self.nir, 1, 32, slot.0, indices) };
        assert!(!result.is_null());
        Def(result, PhantomData)
    }

    pub(crate) fn texture_txl(self, xy: Def<'a>) -> Def<'a> {
        require(xy.shape().0 == 2);
        // SAFETY: Mesa owns the new instruction and both source slots.
        let texture = unsafe { nir_tex_instr_create(self.shader(), 2) };
        require(!texture.is_null());
        // SAFETY: Only this constructor writes the new texture. Initialize
        // the 2D coordinate before emitting the explicit level-zero operand.
        let result = unsafe {
            (*texture).opcode = 2; // nir_texop_txl
            (*texture).dimension = 1; // GLSL_SAMPLER_DIM_2D
            (*texture).coordinates = 2;
            (*texture).destination = 160; // nir_type_float32
            let sources = (*texture).sources;
            sources.write(pectin_color_source(0, xy.0));
            let level = self.imm_float(0.0);
            sources.add(1).write(pectin_color_source(5, level.0));
            let def = (&raw mut (*texture).definition).cast();
            nir_def_init(texture.cast(), def, 4, 32);
            nir_builder_instr_insert(self.nir, texture.cast());
            def
        };
        Def(result, PhantomData)
    }
}

// Independent instructions from compositor_abi.c at 79e240bf, originally
// mfws.c at 2bcf1b8. Share Mesa's checked layouts and primitive constructors
// with the production builders. The reference supplies its own sources,
// result types, indices and instruction order before serialization.
#[cfg(native_color_test)]
impl<'a> Builder<'a> {
    pub(super) fn reference_txl(self, xy: Def<'a>) -> Def<'a> {
        require(xy.shape().0 == 2);
        // SAFETY: The active graph owns this two-source instruction. Write
        // the coordinate and then LOD zero before inserting its four-lane
        // result at the current builder position.
        unsafe {
            let tex = nir_tex_instr_create(self.shader(), 2);
            require(!tex.is_null());
            (*tex).opcode = 2;
            (*tex).dimension = 1;
            (*tex).coordinates = 2;
            (*tex).destination = 160;
            let slots = (*tex).sources;
            slots.write(pectin_color_source(0, xy.0));
            slots
                .add(1)
                .write(pectin_color_source(5, self.imm_float(0.).0));
            let result = (&raw mut (*tex).definition).cast();
            nir_def_init(tex.cast(), result, 4, 32);
            nir_builder_instr_insert(self.nir, tex.cast());
            Def(result, PhantomData)
        }
    }

    pub(super) fn reference_tlb(self, target: u32, component: u32) -> Def<'a> {
        require(target <= 1 && component <= 3);
        // SAFETY: The scalar target is bound to this shader. Mesa takes the
        // checked single-channel indices by value and owns the fresh result.
        let result = unsafe {
            pectin_color_inline_tlb(
                self.nir,
                1,
                32,
                self.imm_int(target as i32).0,
                Tile {
                    _reserved: 0,
                    base: 0,
                    component,
                },
            )
        };
        Def(result, PhantomData)
    }
}
