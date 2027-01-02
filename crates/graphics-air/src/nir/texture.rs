//! Mesa texture builders and synchronous LLVM operand lookup.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Builder, Def, Pred, values::Values};
use crate::air2nir::texture::Resource;
use crate::llvm::{Value, ir::Instruction};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

// The linked Mesa headers check these values in air_math_abi.c.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dim {
    D1 = 0,
    D2 = 1,
    D3 = 2,
    Cube = 3,
    Ms = 8,
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Float = 160,
    Int = 34,
    Uint = 36,
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Sample = 0,
    Bias = 1,
    Level = 2,
    Grad = 3,
    Fetch = 4,
    FetchMs = 5,
    Size = 8,
    Lod = 9,
    Gather = 10,
    Levels = 11,
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Input {
    Coord = 0,
    Compare = 2,
    Offset = 3,
    Bias = 4,
    Lod = 5,
    MinLod = 6,
    Sample = 9,
    Ddx = 11,
    Ddy = 12,
}

pub(crate) struct Texture {
    pub dim: Dim,
    pub op: Op,
    pub texel: Texel,
    pub texture: u32,
    pub sampler: u32,
    pub array: bool,
    pub shadow: bool,
    pub coords: u8,
    pub component: u8,
}

#[derive(Clone, Copy)]
pub(crate) struct Source<'a>(pub Input, pub Def<'a>);

/// Mesa owns the use links in each operand. A texture source begins with
/// its nir_src, followed by the source kind.
#[repr(C)]
pub struct TextureSource {
    _links: [MaybeUninit<u64>; 3],
    pub value: Ptr,
    pub kind: u32,
}

/// Pinned Mesa texture layout shared by AIR and the Metal compiler. The
/// private fields include instruction links, packed flags and padding.
#[repr(C)]
pub struct TextureInstruction {
    instruction: [MaybeUninit<u64>; 4],
    pub definition: [MaybeUninit<u64>; 3],
    pub dimension: u32,
    pub destination: u8,
    pub opcode: u32,
    pub sources: *mut TextureSource,
    pub source_count: u32,
    pub coordinates: u32,
    pub array: bool,
    pub shadow: bool,
    _shadow_and_sparse: [MaybeUninit<u8>; 2],
    gather_flags: u8,
    _flags: [MaybeUninit<u8>; 19],
    pub texture: u32,
    _texture_array_size: MaybeUninit<u32>,
    pub sampler: u32,
    _second_sampler: MaybeUninit<u32>,
    pub backend_flags: u32,
}

const _: () = {
    assert!(size_of::<TextureSource>() == 40 && align_of::<TextureSource>() == 8);
    assert!(offset_of!(TextureSource, value) == 24 && offset_of!(TextureSource, kind) == 32);
    assert!(size_of::<TextureInstruction>() == 136 && align_of::<TextureInstruction>() == 8);
    assert!(
        offset_of!(TextureInstruction, instruction) == 0
            && offset_of!(TextureInstruction, definition) == 32
    );
    assert!(
        offset_of!(TextureInstruction, dimension) == 56
            && offset_of!(TextureInstruction, destination) == 60
    );
    assert!(
        offset_of!(TextureInstruction, opcode) == 64
            && offset_of!(TextureInstruction, sources) == 72
    );
    assert!(
        offset_of!(TextureInstruction, coordinates) == 84
            && offset_of!(TextureInstruction, array) == 88
    );
    assert!(
        offset_of!(TextureInstruction, shadow) == 89
            && offset_of!(TextureInstruction, texture) == 112
    );
    assert!(offset_of!(TextureInstruction, source_count) == 80);
    assert!(offset_of!(TextureInstruction, gather_flags) == 92);
    assert!(offset_of!(TextureInstruction, sampler) == 120);
    assert!(offset_of!(TextureInstruction, backend_flags) == 128);
};

type Ptr = *mut c_void;

// SAFETY: air_math_abi.c checks these layouts and supplies Mesa's inline
// source constructor. Mesa zeroes each fresh texture instruction.
unsafe extern "C" {
    fn nir_tex_instr_create(shader: Ptr, count: u32) -> *mut TextureInstruction;
    safe static pectin_air_inline_tex_src_for_ssa: unsafe extern "C" fn(u32, Ptr) -> TextureSource;
    fn nir_def_init(instr: Ptr, def: Ptr, components: u32, bits: u32);
    fn nir_builder_instr_insert(b: Builder<'_>, instr: Ptr);
}

impl TextureInstruction {
    /// # Safety
    /// Lend a live, detached instruction with a free source slot. The input
    /// kind must match the supplied definition in the same shader.
    #[cfg(feature = "compiler-test")]
    pub unsafe fn append(&mut self, kind: u32, value: Ptr) {
        // SAFETY: The caller retains the source capacity and shader.
        unsafe {
            let source = pectin_air_inline_tex_src_for_ssa(kind, value);
            self.sources.add(self.source_count as usize).write(source);
            self.source_count += 1;
        }
    }

    /// # Safety
    /// Keep the detached instruction and every initialized source alive
    /// in this builder's shader. Insert the instruction exactly once.
    #[cfg(feature = "compiler-test")]
    pub unsafe fn insert(&mut self, builder: Ptr, count: u32) -> Ptr {
        let instruction = (self as *mut Self).cast();
        let def = (&raw mut self.definition).cast();
        // SAFETY: The linked definition occupies the checked field of this
        // fresh instruction. The caller owns the private builder cursor.
        unsafe {
            nir_def_init(instruction, def, count, 32);
            nir_builder_instr_insert(Builder(builder, core::marker::PhantomData), instruction);
        }
        def
    }

    pub fn component(&self) -> u8 {
        self.gather_flags & 3
    }

    pub fn set_component(&mut self, component: u32) {
        // Clang packs the two-bit selector before the other gather flags.
        self.gather_flags = (self.gather_flags & !3) | (component as u8 & 3);
    }
}

inline! {
    pad_vec4(x: Def<'a>) -> Def where assert!(x.components() <= 4);
    raster_samples => load_rasterization_samples_amd() -> Def;
}

impl<'a> Builder<'a> {
    pub(crate) fn texture(self, spec: &Texture, sources: &[Source<'a>], width: u32) -> Def<'a> {
        assert!(sources.len() <= 6 && (1..=4).contains(&width));
        assert!(spec.coords <= 4 && spec.component < 4);
        // SAFETY: The shader owns the fresh texture and one slot per source.
        // No other builder can observe it before insertion. Copy sources in
        // the original order, then initialize the checked-width result.
        let result = unsafe {
            let t = nir_tex_instr_create(self.shader_ptr(), sources.len() as u32);
            (*t).dimension = spec.dim as u32;
            (*t).opcode = spec.op as u32;
            (*t).destination = spec.texel as u8;
            (*t).texture = spec.texture;
            (*t).sampler = spec.sampler;
            (*t).array = spec.array;
            (*t).shadow = spec.shadow;
            (*t).coordinates = u32::from(spec.coords);
            (*t).set_component(u32::from(spec.component));
            for (index, &Source(kind, value)) in sources.iter().enumerate() {
                let source = pectin_air_inline_tex_src_for_ssa(kind as u32, value.0);
                (*t).sources.add(index).write(source);
            }
            let def = (&raw mut (*t).definition).cast();
            nir_def_init(t.cast(), def, width, 32);
            nir_builder_instr_insert(self, t.cast());
            def
        };
        Def(result, self.1)
    }

    pub(crate) fn image_store(self, spec: &Texture, coord: Def<'a>, data: Def<'a>, lod: Def<'a>) {
        assert!(coord.components() == 4 && data.components() == 4);
        let format = match spec.texel {
            Texel::Float => 24,
            Texel::Int => 20,
            Texel::Uint => 16,
        };
        let sources = [
            self.imm_int(spec.texture as i32),
            coord,
            self.imm_int(0),
            data,
            lod,
        ];
        self.store_image(
            spec.texture,
            spec.dim as u32,
            spec.array,
            format,
            spec.texel,
            sources,
        );
    }
}

pub(crate) struct Operand<'a> {
    pub(super) def: Def<'a>,
    pub(super) kind: u32,
    pub(super) slot: u32,
}

pub(crate) trait Lookup<'a> {
    fn definition(&mut self, value: Value<'a>, keep_undef: bool) -> Option<Def<'a>>;
    fn binding(&mut self, value: Value<'a>) -> Operand<'a>;
}

impl<'a> Lookup<'a> for &mut Values<'a> {
    fn definition(&mut self, value: Value<'a>, keep_undef: bool) -> Option<Def<'a>> {
        let def = self.plain(value)?;
        (keep_undef || !self.failed()).then_some(def)
    }

    fn binding(&mut self, value: Value<'a>) -> Operand<'a> {
        self.resource(value)
    }
}

pub(crate) struct Call<'a, L> {
    pub(super) lookup: L,
    pub inst: Instruction<'a>,
    pub count: u32,
    pub fragment: bool,
    pub int64: bool,
}

impl<'a, 's> Call<'a, &'s mut Values<'a>> {
    pub(crate) fn new(
        values: &'s mut Values<'a>,
        inst: Instruction<'a>,
        count: u32,
        fragment: bool,
    ) -> Self {
        Self {
            inst,
            count,
            fragment,
            int64: values.int64,
            lookup: values,
        }
    }
}

impl<'a, L: Lookup<'a>> Call<'a, L> {
    // Mandatory inputs follow LLVMGetOperand, including the callee on
    // short calls so the existing lookup still diagnoses that operand.
    pub(crate) fn operand(&self, index: u32) -> Option<Value<'a>> {
        self.inst.operands().nth(index as usize)
    }

    pub(crate) fn arg(&self, index: u32) -> Option<Value<'a>> {
        if index >= self.count {
            return None;
        }
        self.operand(index)
    }

    // OpenCL dimensions retain the undef produced on lookup failure. Other
    // APIs diagnose the failure and stop before emitting the operation.
    pub(crate) fn resolve_or_undef(&mut self, value: Value<'a>) -> Option<Def<'a>> {
        value
            .present()
            .then(|| self.lookup.definition(value, true))?
    }

    pub(crate) fn resolve(&mut self, value: Value<'a>) -> Option<Def<'a>> {
        value
            .present()
            .then(|| self.lookup.definition(value, false))?
    }

    fn binding(&mut self, index: u32) -> Option<Operand<'a>> {
        let value = self.operand(index)?;
        Some(self.lookup.binding(value))
    }

    pub(crate) fn shared_offset(&mut self, index: u32) -> Option<Def<'a>> {
        let operand = self.binding(index)?;
        (operand.kind == 4 && !operand.def.0.is_null()).then_some(operand.def)
    }

    pub(crate) fn resource(&mut self, index: u32) -> Option<Resource<'a>> {
        let operand = self.binding(index)?;
        let nn = operand.def;
        Some(Resource {
            kind: operand.kind,
            slot: operand.slot,
            nonnull: (operand.kind == 8 && !nn.0.is_null()).then_some(Pred(nn.0, nn.1)),
        })
    }
}
