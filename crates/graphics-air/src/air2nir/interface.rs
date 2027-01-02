//! Decode the Metal argument and return records before Mesa creates I/O
//! variables. LLVM can supply longer records than the Metal ABI consumes.

mod bindings;

use super::specialize::{integer_expression, predicate};
use super::{analysis, compute, imageblock};
use crate::llvm::ir::{Scalar, Type};
use crate::llvm::{MAX_OPS, Value};
use crate::nir::{Builder, Def};
use crate::storage::Diagnostic;
pub(crate) use bindings::Outputs;
use core::fmt::Write;

#[derive(Default)]
pub(crate) struct Binding<'m> {
    kind: Value<'m>,
    detail: Value<'m>,
    members: Value<'m>,
    address_space: Option<i64>,
    target: i64,
    clip_count: Option<i64>,
    pub index: u32,
    location: u32,
    size: u32,
    pub present: bool,
    uniform: bool,
    unused: bool,
    flat: bool,
    linear: bool,
    centroid: bool,
    sample: bool,
    second_source: bool,
    any_depth: bool,
}

fn has(values: &[Value<'_>], key: &[u8]) -> bool {
    values.iter().any(|value| value.string() == Some(key))
}

fn field<'m>(values: &[Value<'m>], key: &[u8]) -> Option<Value<'m>> {
    let index = values.iter().position(|v| v.string() == Some(key))?;
    values.get(index + 1).copied()
}

// This scan precedes specialization of the argument list. It includes
// predicated records, as did the original fragment interpolation decision.
fn per_sample(args: Value<'_>) -> bool {
    let mut entries = [Value::default(); MAX_OPS];
    args.record(&mut entries).iter().any(|arg| {
        let mut storage = [Value::default(); MAX_OPS];
        let values = arg.record(&mut storage);
        let values = &values[..values.len().min(32)];
        match values.get(1).and_then(|v| v.string()) {
            Some(b"air.sample_id") => true,
            Some(b"air.fragment_input" | b"air.position") => has(values, b"air.sample"),
            _ => false,
        }
    })
}

// An absent input still occupies an argument index. An absent output
// likewise retains its member in a returned structure.
pub(crate) fn binding(node: Value<'_>, output: bool) -> Option<Binding<'_>> {
    let mut values = [Value::default(); MAX_OPS];
    let count = node
        .record(&mut values)
        .len()
        .min(if output { 16 } else { 32 });
    let at = usize::from(!output);
    let index = if output { 0 } else { values[0].int(-1) as u32 };
    let (present, len) = predicate(&mut values[..count], at)?;
    let mut result = Binding {
        index,
        present,
        target: -1,
        ..Binding::default()
    };
    if !present {
        return Some(result);
    }
    let fields = &values[..len];
    result.kind = fields.get(at).copied().unwrap_or_default();
    result.detail = fields.get(at + 1).copied().unwrap_or_default();
    let kind = result.kind.string().unwrap_or_default();
    if kind == b"air.render_target" {
        result.target = integer_expression(result.detail).unwrap_or(-1);
    }
    if output {
        if kind == b"air.render_target" {
            result.second_source = fields.get(2).copied().and_then(integer_expression) == Some(1);
        }
        if let Some(size) = field(fields, b"air.clip_distance_array_size") {
            result.clip_count = Some(size.int(0));
        }
        result.any_depth =
            field(fields, b"air.depth_qualifier").and_then(Value::string) == Some(b"air.any");
        return Some(result);
    }

    result.uniform = matches!(
        kind,
        b"air.threadgroup_position_in_grid"
            | b"air.threads_per_threadgroup"
            | b"air.threadgroups_per_grid"
            | b"air.threads_per_grid"
            | b"air.threads_per_simdgroup"
            | b"air.simdgroups_per_threadgroup"
            | b"air.buffer"
            | b"air.indirect_buffer"
            | b"air.texture"
            | b"air.sampler"
            | b"air.imageblock"
    );
    result.unused = has(fields, b"air.arg_unused");
    result.location = field(fields, b"air.location_index").map_or(0, |v| v.int(0) as u32);
    if let Some(space) = field(fields, b"air.address_space") {
        result.address_space = Some(space.int(0));
    }
    let size_key: &[u8] = if kind == b"air.imageblock" {
        result.members = field(fields, b"air.struct_type_info").unwrap_or_default();
        b"air.imageblock_data_size"
    } else {
        b"air.buffer_size"
    };
    result.size = field(fields, size_key).map_or(0, |v| v.int(0) as u32);
    result.sample = has(fields, b"air.sample");
    result.flat = has(fields, b"air.flat");
    result.linear = has(fields, b"air.no_perspective");
    result.centroid = has(fields, b"air.centroid");
    Some(result)
}

// Stage indices are in the same order as air2nir::stage.
pub(crate) const VERTEX: u32 = 0;
pub(crate) const FRAGMENT: u32 = 1;
pub(crate) const COMPUTE: u32 = 2;
const PARAM_UBO: u32 = 31;
const CL_ARGUMENTS: u32 = 3;
const THREADGROUP_BUFFERS: u32 = 31;

// This table is shared by the two stage translations of a render pipeline.
// Compare the full incoming name, then store at most 127 bytes plus NUL,
// matching varying_slot's strcmp and snprintf even for long names.
#[repr(C)]
pub struct Varyings {
    count: u32,
    names: [[u8; 128]; 32],
}

const _: () = {
    assert!(core::mem::offset_of!(Varyings, count) == 0);
    assert!(core::mem::offset_of!(Varyings, names) == 4);
};

impl Default for Varyings {
    fn default() -> Self {
        Self {
            count: 0,
            names: [[0; 128]; 32],
        }
    }
}

impl Varyings {
    pub fn count(&self) -> u32 {
        self.count
    }

    /// A validated cache hit restores the published varying count. The
    /// pair is already translated, so there are no names left to link.
    pub fn restore_count(&mut self, count: u32) {
        self.count = count;
    }

    fn slot(&mut self, name: &[u8]) -> Result<u32, Problem> {
        for (i, saved) in self.names.iter().take(self.count as usize).enumerate() {
            if saved.split(|&b| b == 0).next() == Some(name) {
                return Ok(i as u32);
            }
        }
        let slot = self.count;
        let dest = self.names.get_mut(slot as usize).ok_or(Problem::Varyings)?;
        let len = name.len().min(dest.len() - 1);
        dest[..len].copy_from_slice(&name[..len]);
        dest[len] = 0;
        self.count += 1;
        Ok(slot)
    }
}

// Only Rust interprets these operations. Names borrow the LLVM module.
#[derive(Clone, Copy)]
pub(crate) enum InputOp {
    Null,
    Undef,
    Vertex,
    UniformBuffer,
    StorageBuffer,
    Shared,
    Texture,
    Sampler,
    Flat,
    Linear,
    Smooth,
    SampleId,
    SampleMask,
    Position,
    Fetch,
    Layer,
    FrontFace,
    PointCoord,
    VertexId,
    InstanceId,
    BaseInstance,
    BaseVertex,
    Imageblock,
    Tile,
}

#[derive(Clone, Copy)]
pub(crate) enum OutputOp {
    Absent,
    Clip,
    Position,
    PointSize,
    Varying,
    Color,
    SecondSource,
    Depth,
    Stencil,
    SampleMask,
    Layer,
}

#[derive(Default)]
pub(crate) struct Plan<'m> {
    pub name: Value<'m>,
    pub location: u32,
    pub size: u32,
    pub components: u32,
    pub bits: u32,
    pub floating: bool,
    pub center: bool,
    pub centroid: bool,
    pub sample: bool,
}

impl Plan<'_> {
    fn numeric(ty: &Type, int64: bool) -> Self {
        let mut plan = Self::default();
        if let Some(shape) = analysis::shape(ty.scalar, int64).filter(|s| s.supported()) {
            plan.components = ty.components;
            plan.bits = shape.bits;
            plan.floating = shape.is_float;
        }
        plan
    }

    // VPM, varying and tile-buffer paths use 32 bits. Half-width
    // components convert at the boundary.
    fn io_type(&self) -> bool {
        matches!(self.bits, 16 | 32) && self.components <= 4
    }
}

pub(crate) enum Input<'a> {
    Skip,
    Emit(InputOp, Plan<'a>),
    Value(Def<'a>),
}

pub(crate) enum Problem {
    Predicate,
    Argument,
    Vertex,
    OpenClBuffers,
    SharedStage,
    SharedIndex,
    AddressSpace,
    BufferIndex,
    TextureIndex,
    SamplerIndex,
    Fragment,
    InputTarget,
    TileMember,
    EmptyTile,
    Imageblock,
    InputKind,
    Output,
    Clip,
    OutputTarget,
    Depth,
    OutputKind,
    Varyings,
}

pub(crate) struct Error<'m> {
    pub problem: Problem,
    pub index: u32,
    pub number: i64,
    pub offset: i64,
    pub name: Value<'m>,
}

impl From<Problem> for Error<'_> {
    fn from(problem: Problem) -> Self {
        Self {
            problem,
            index: 0,
            number: 0,
            offset: 0,
            name: Value::default(),
        }
    }
}

impl<'m> Error<'m> {
    pub(crate) fn report(self, mut msg: Diagnostic<'_>) {
        use Problem::*;
        let n = self.number;
        let _ = match self.problem {
            Predicate => msg.write_str("function-constant predicate did not fold"),
            Argument => msg.write_str("malformed argument metadata"),
            Vertex => msg.write_str("unsupported vertex input type/location"),
            OpenClBuffers => write!(msg, "more than {} buffer arguments", PARAM_UBO - CL_ARGUMENTS),
            SharedStage => msg.write_str("threadgroup buffer argument outside compute shader"),
            SharedIndex => write!(msg, "threadgroup buffer argument index {n}"),
            AddressSpace => write!(msg, "unsupported buffer address space {n}"),
            BufferIndex => write!(msg, "unsupported buffer argument index {n}"),
            TextureIndex => write!(msg, "unsupported texture argument index {n}"),
            SamplerIndex => write!(msg, "unsupported sampler argument index {n}"),
            Fragment => msg.write_str("unsupported fragment input"),
            InputTarget => write!(msg, "unsupported render_target input (index {n})"),
            TileMember => write!(msg,
                "implicit imageblock member {}: render target {n} at {} not supported",
                self.index, self.offset),
            EmptyTile => msg.write_str(
                "implicit imageblock without render target members (only [[color(n)]] tile memory is supported)"),
            Imageblock => {
                msg.push(b"argument kind air.imageblock (");
                msg.push(self.name.string().unwrap_or(b"unknown"));
                msg.write_str(") not supported on V3D")
            }
            InputKind | OutputKind => {
                if matches!(self.problem, InputKind) {
                    msg.push(b"argument kind ");
                } else {
                    msg.push(b"output kind ");
                }
                msg.push(self.name.string().unwrap_or(b"(null)"));
                msg.write_str(" not supported yet")
            }
            Output => msg.write_str("unsupported output"),
            Clip => msg.write_str("unsupported clip distance array"),
            OutputTarget => write!(msg, "unsupported render_target output (index {n})"),
            Depth => msg.write_str("unsupported fragment depth type or qualifier"),
            Varyings => msg.write_str("too many varyings"),
        };
    }

    fn number(problem: Problem, number: impl Into<i64>) -> Self {
        Self {
            number: number.into(),
            ..problem.into()
        }
    }

    fn name(problem: Problem, name: Value<'m>) -> Self {
        Self {
            name,
            ..problem.into()
        }
    }
}

// The caller initializes the stage, integer mode and buffer access flags.
// The other fields accumulate in metadata order, including on failures.
#[derive(Default)]
pub(crate) struct Interface {
    pub uniform_args: u64,
    pub tg_mask: u32,
    pub tile_mask: u32,
    pub offsets: [u32; 8],
    pub targets: [u32; 8],
    pub members: u32,
    pub stage: u32,
    pub int64: bool,
    pub opencl: bool,
    pub vertex_stores: bool,
    pub simd32: bool,
    pub per_sample: bool,
}

pub(crate) struct ReturnType {
    pub ty: Type,
    pub scalar_float: bool,
    pub float_array: Option<u32>,
}

impl Interface {
    pub(crate) fn prepare(&mut self, function: Value<'_>, inputs: Value<'_>) {
        self.int64 = analysis::uses_int64(function);
        self.vertex_stores = self.stage == VERTEX && analysis::stores_device_memory(function);
        self.simd32 = self.stage == COMPUTE && imageblock::has_implicit_imageblock(inputs);
        self.per_sample = self.stage == FRAGMENT && per_sample(inputs);
    }

    fn buffer<'m>(&mut self, space: i64, loc: &mut u32) -> Result<InputOp, Error<'m>> {
        if space == 3 {
            if self.stage != COMPUTE {
                return Err(Problem::SharedStage.into());
            }
            if *loc >= THREADGROUP_BUFFERS || self.tg_mask & (1 << *loc) != 0 {
                return Err(Error::number(Problem::SharedIndex, *loc));
            }
            self.tg_mask |= 1 << *loc;
            return Ok(InputOp::Shared);
        }

        // Apple's OpenCL runtime reserves the first three buffer slots.
        if self.opencl {
            if *loc >= PARAM_UBO - CL_ARGUMENTS {
                return Err(Problem::OpenClBuffers.into());
            }
            *loc += CL_ARGUMENTS;
        }
        let op = match space {
            1 if self.stage == COMPUTE || self.vertex_stores => InputOp::StorageBuffer,
            1 | 2 => InputOp::UniformBuffer,
            _ => return Err(Error::number(Problem::AddressSpace, space)),
        };
        if *loc >= 32 {
            return Err(Error::number(Problem::BufferIndex, *loc));
        }
        Ok(op)
    }

    fn tile_members<'m>(&mut self, members: Value<'m>) -> Result<(), Error<'m>> {
        let mut storage = [Value::default(); MAX_OPS];
        let fields = members.record(&mut storage);
        for (index, pair) in fields.windows(2).enumerate() {
            if pair[0].string() != Some(b"air.render_target") {
                continue;
            }
            // A member tuple starts five operands before its render-target tag.
            let offset = index.checked_sub(5).map_or(-1, |i| fields[i].int(-1));
            let target = pair[1].int(-1);
            if offset < 0 || !(0..8).contains(&target) || self.members >= 8 {
                return Err(Error {
                    index: index as u32,
                    offset,
                    ..Error::number(Problem::TileMember, target)
                });
            }
            self.offsets[self.members as usize] = offset as u32;
            self.targets[self.members as usize] = target as u32;
            self.members += 1;
            self.tile_mask |= 1 << target;
        }
        Ok(())
    }

    fn imageblock<'m>(&mut self, binding: &Binding<'m>) -> Result<InputOp, Error<'m>> {
        match (self.stage, binding.detail.string()) {
            (COMPUTE, Some(b"implicit")) => {
                self.tile_members(binding.members)?;
                if self.members == 0 {
                    return Err(Problem::EmptyTile.into());
                }
                Ok(InputOp::Tile)
            }
            (COMPUTE, Some(b"explicit")) if binding.size != 0 => Ok(InputOp::Imageblock),
            _ => Err(Error::name(Problem::Imageblock, binding.detail)),
        }
    }

    pub(crate) fn input<'a>(
        &mut self,
        b: Builder<'a>,
        tile: &mut compute::TileCoordinates<'a>,
        varyings: Option<&mut Varyings>,
        binding: Binding<'a>,
        arg: Value<'a>,
    ) -> Result<Input<'a>, Error<'a>> {
        use InputOp::*;
        let Some(ty) = arg.value_type() else {
            return if binding.present {
                Err(Problem::Argument.into())
            } else {
                Ok(Input::Skip)
            };
        };
        let mut plan = Plan::numeric(&ty, self.int64);
        if !binding.present {
            // A runtime guard may still use a specialized-away resource.
            // Null pointers read as zero and drop stores. Numeric arguments
            // keep their original width and component count.
            return Ok(if arg.is_pointer() {
                Input::Emit(Null, plan)
            } else if plan.bits != 0 {
                Input::Emit(Undef, plan)
            } else {
                Input::Skip
            });
        }
        let kind = binding.kind.string().ok_or(Problem::Argument)?;
        if binding.uniform && binding.index < 64 {
            self.uniform_args |= 1 << binding.index;
        }
        plan.location = binding.location;
        plan.size = binding.size;
        let fragment = self.stage == FRAGMENT;
        let op = match kind {
            b"air.vertex_input" => {
                if !plan.io_type() || plan.location >= 16 {
                    return Err(Problem::Vertex.into());
                }
                Vertex
            }
            b"air.buffer" | b"air.indirect_buffer" | b"air.constant" => {
                // Simulator modules may omit the metadata address space.
                // LLVMGetPointerAddressSpace is unsigned, so the original
                // non-pointer sentinel -1 becomes UINT_MAX before widening.
                let space = binding.address_space.unwrap_or_else(|| match ty.scalar {
                    Scalar::Pointer(space) if arg.is_pointer() => i64::from(space),
                    _ => i64::from(u32::MAX),
                });
                self.buffer(space, &mut plan.location)?
            }
            b"air.texture" => {
                if plan.location >= 32 {
                    return Err(Error::number(Problem::TextureIndex, plan.location));
                }
                Texture
            }
            b"air.sampler" => {
                if plan.location >= 32 {
                    return Err(Error::number(Problem::SamplerIndex, plan.location));
                }
                Sampler
            }
            b"air.fragment_input" => {
                if !plan.io_type() {
                    return Err(Problem::Fragment.into());
                }
                let name = binding.detail.string().ok_or(Problem::Fragment)?;
                plan.name = binding.detail;
                plan.location = varyings.ok_or(Problem::Varyings)?.slot(name)?;
                plan.sample = binding.sample;
                plan.centroid = binding.centroid;
                // During per-sample shading Metal's center inputs still use
                // the pixel center. Ask V3D for an explicit zero offset.
                plan.center = self.per_sample && !binding.flat && !plan.centroid && !plan.sample;
                if binding.flat {
                    Flat
                } else if binding.linear {
                    Linear
                } else {
                    Smooth
                }
            }
            b"air.sample_id" if fragment => SampleId,
            b"air.sample_mask_in" if fragment => SampleMask,
            b"air.position" if fragment && binding.unused => {
                plan.components = 4;
                plan.bits = 32;
                Undef
            }
            b"air.position" if fragment => {
                plan.center = self.per_sample && !binding.sample;
                Position
            }
            b"air.render_target" if fragment => {
                if !(0..8).contains(&binding.target) || !plan.floating {
                    return Err(Error::number(Problem::InputTarget, binding.target));
                }
                plan.location = binding.target as u32;
                plan.components = plan.components.min(4);
                Fetch
            }
            b"air.render_target_array_index" if fragment => Layer,
            b"air.front_facing" if fragment => FrontFace,
            b"air.point_coord" if fragment => PointCoord,
            b"air.vertex_id" => VertexId,
            b"air.instance_id" => InstanceId,
            b"air.base_instance" => BaseInstance,
            b"air.base_vertex" => BaseVertex,
            b"air.imageblock" => self.imageblock(&binding)?,
            _ => {
                let value = match kind {
                    // V3D has one view and no vertex amplification.
                    b"air.amplification_id" => Some(b.imm_int(0)),
                    b"air.amplification_count" => Some(b.imm_int(1)),
                    _ => compute::thread_value(b, kind, self.simd32.then_some(tile)),
                };
                if let Some(value) = value {
                    return Ok(Input::Value(compute::cast_sysval(b, value, ty, self.int64)));
                }
                if !binding.unused {
                    return Err(Error::name(Problem::InputKind, binding.kind));
                }
                plan.components = 1;
                plan.bits = 32;
                Undef
            }
        };
        Ok(Input::Emit(op, plan))
    }

    pub(crate) fn output<'m>(
        &self,
        varyings: Option<&mut Varyings>,
        binding: Binding<'m>,
        result: Option<ReturnType>,
    ) -> Result<(OutputOp, Plan<'m>), Error<'m>> {
        use OutputOp::*;
        if !binding.present {
            return Ok((Absent, Plan::default()));
        }
        let result = result.ok_or(Problem::Output)?;
        let kind = binding.kind.string().ok_or(Problem::Output)?;
        let mut plan = Plan::numeric(&result.ty, self.int64);
        plan.name = binding.kind;
        if kind == b"air.clip_distance" && self.stage == VERTEX {
            // OpenGL omits the explicit count. The return array is still
            // authoritative, even when a six- or seven-lane SSA value is padded.
            let length = result.float_array.ok_or(Problem::Clip)?;
            let count = binding.clip_count.unwrap_or(i64::from(length));
            if !(1..=8).contains(&count) || count != i64::from(length) {
                return Err(Problem::Clip.into());
            }
            plan.components = length;
            return Ok((Clip, plan));
        }
        if !plan.io_type() {
            return Err(Problem::Output.into());
        }
        let op = match kind {
            b"air.position" => Position,
            b"air.point_size" => PointSize,
            b"air.vertex_output" => {
                plan.location = varyings
                    .ok_or(Problem::Varyings)?
                    .slot(binding.detail.string().unwrap_or(b"?"))?;
                Varying
            }
            b"air.render_target" => {
                if !(0..8).contains(&binding.target) {
                    return Err(Error::number(Problem::OutputTarget, binding.target));
                }
                plan.location = binding.target as u32;
                if binding.second_source {
                    SecondSource
                } else {
                    Color
                }
            }
            b"air.depth" if self.stage == FRAGMENT => {
                if !result.scalar_float || !binding.any_depth {
                    return Err(Problem::Depth.into());
                }
                Depth
            }
            b"air.stencil" if self.stage == FRAGMENT => Stencil,
            b"air.sample_mask" if self.stage == FRAGMENT => SampleMask,
            b"air.render_target_array_index" if self.stage == VERTEX => Layer,
            _ => return Err(Error::name(Problem::OutputKind, binding.kind)),
        };
        Ok((op, plan))
    }
}
