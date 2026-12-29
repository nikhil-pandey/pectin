//! Mesa texture builders and the synchronous operand lookup in air_lower.h.

use super::{Builder, Def, Pred, values::Values};
use crate::air2nir::texture::Resource;
use crate::llvm::{Value, ir::Instruction};
#[cfg(feature = "comparison")]
use crate::{
    air2nir::texture::{self, Output},
    llvm::ir::PointerSource,
};
#[cfg(feature = "comparison")]
use core::ffi::c_char;
use core::ffi::c_void;
use core::mem::{offset_of, size_of};
#[cfg(feature = "comparison")]
use core::ptr::{null, null_mut};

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

#[repr(C)]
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

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Source<'a>(pub Input, pub Def<'a>);

const _: () = {
    assert!(align_of::<Texture>() == 4);
    assert!(size_of::<Texture>() == 24 && offset_of!(Texture, array) == 20);
    assert!(offset_of!(Texture, component) == 23);
    assert!(align_of::<Source>() == 8);
    assert!(size_of::<Source>() == 16 && offset_of!(Source, 1) == 8);
};

// SAFETY: air_math_abi.c consumes the borrowed records during the call and
// attaches the new instruction to the builder's shader.
unsafe extern "C" {
    fn pectin_nir_texture<'a>(
        b: Builder<'a>,
        spec: &Texture,
        sources: *const Source<'a>,
        count: u32,
        width: u32,
    ) -> Def<'a>;
    fn pectin_nir_image_store<'a>(
        b: Builder<'a>,
        dim: Dim,
        array: bool,
        texel: Texel,
        slot: u32,
        coord: Def<'a>,
        data: Def<'a>,
        lod: Def<'a>,
    );
}

builders! {
    "pectin_nir_math_";
    pad_vec4(x: Def<'a>) -> Def if x.components() <= 4;
    raster_samples() -> Def;
}

impl<'a> Builder<'a> {
    pub(crate) fn texture(self, spec: &Texture, sources: &[Source<'a>], width: u32) -> Def<'a> {
        assert!(sources.len() <= 6 && (1..=4).contains(&width));
        assert!(spec.coords <= 4 && spec.component < 4);
        // SAFETY: Every source belongs to this shader. Mesa copies the
        // checked prefix into an instruction allocated for that exact count.
        unsafe { pectin_nir_texture(self, spec, sources.as_ptr(), sources.len() as u32, width) }
    }

    pub(crate) fn image_store(self, spec: &Texture, coord: Def<'a>, data: Def<'a>, lod: Def<'a>) {
        assert!(coord.components() == 4 && data.components() == 4);
        // SAFETY: The image and operand handles belong to this shader and
        // the packed coordinates and value are four-component vectors.
        unsafe {
            pectin_nir_image_store(
                self,
                spec.dim,
                spec.array,
                spec.texel,
                spec.texture,
                coord,
                data,
                lod,
            )
        }
    }
}

#[repr(C)]
pub(crate) struct Operand<'a> {
    pub(super) def: Def<'a>,
    pub(super) kind: u32,
    pub(super) slot: u32,
}

#[cfg(feature = "comparison")]
#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    error: *const c_char,
    kind: u32,
    slot: u32,
    dimension: u8,
    gradients: bool,
}

#[cfg(feature = "comparison")]
const _: () = {
    assert!(align_of::<Operand>() == 8);
    assert!(size_of::<Operand>() == 16 && offset_of!(Operand, kind) == 8);
    assert!(offset_of!(Operand, slot) == 12);
    assert!(align_of::<ResultSlot>() == 8);
    assert!(size_of::<ResultSlot>() == 32 && offset_of!(ResultSlot, error) == 8);
    assert!(offset_of!(ResultSlot, kind) == 16 && offset_of!(ResultSlot, slot) == 20);
    assert!(offset_of!(ResultSlot, dimension) == 24 && offset_of!(ResultSlot, gradients) == 25);
};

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

#[cfg(feature = "comparison")]
#[repr(C)]
pub(super) struct Script<'a> {
    data: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, Value<'a>, bool) -> Operand<'a>,
}

#[cfg(feature = "comparison")]
const _: () = {
    type Reader = Script<'static>;
    assert!(size_of::<Reader>() == 16 && align_of::<Reader>() == 8);
    assert!(offset_of!(Reader, data) == 0 && offset_of!(Reader, read) == 8);
};

#[cfg(feature = "comparison")]
impl<'a> Lookup<'a> for Script<'a> {
    fn definition(&mut self, value: Value<'a>, _keep_undef: bool) -> Option<Def<'a>> {
        // SAFETY: The script supplies a shader-owned definition or null.
        let def = unsafe { (self.read)(self.data, value, true) }.def;
        (!def.0.is_null()).then_some(def)
    }

    fn binding(&mut self, value: Value<'a>) -> Operand<'a> {
        // SAFETY: The script supplies the operand's slot and optional definition.
        unsafe { (self.read)(self.data, value, false) }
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

/// # Safety
/// Supply a live call instruction and its argument count, an exclusive
/// builder and a writable output. The
/// comparison supplies a synchronous lookup bound to the builder returning
/// a definition from this shader or null, and an optional texture predicate
/// or shared pointer offset for a resource.
// SAFETY: Sole definition of mf_air_texture_call in air_lower.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_texture_call<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    count: u32,
    fragment: bool,
    int64: bool,
    lookup: Script<'a>,
    out: *mut ResultSlot,
) -> bool {
    let PointerSource::Instruction(inst) = value.pointer_source() else {
        return false;
    };
    let mut call = Call {
        lookup,
        inst,
        count,
        fragment,
        int64,
    };
    let mut effects = texture::Effects::default();
    let Some(result) = texture::emit(b, &mut call, &mut effects) else {
        return false;
    };
    let mut slot = ResultSlot {
        value: null_mut(),
        error: null(),
        kind: 0,
        slot: effects.slot.unwrap_or(u32::MAX),
        dimension: effects.dimension,
        gradients: effects.gradients,
    };
    match result {
        Ok(Output::Value(value)) => slot.value = value.0,
        Ok(Output::Sample(value)) => {
            slot.kind = 1;
            slot.value = value.0;
        }
        Ok(Output::Texture) => slot.kind = 8,
        Ok(Output::Sampler) => slot.kind = 9,
        Ok(Output::Store) => {}
        Err(error) => slot.error = error.as_ptr(),
    }
    // SAFETY: The caller owns an aligned, writable mf_air_texture_result.
    unsafe { out.write(slot) };
    true
}
