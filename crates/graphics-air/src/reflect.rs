//! Metal resource bindings and vertex attributes from AIR function metadata.
//! See graphics/compiler/air_reflect.h for the tree Metal consumes.
mod ffi;
#[cfg(any(all(test, not(feature = "comparison")), native_reflection_test))]
mod reference;
#[cfg(any(all(test, not(feature = "comparison")), native_reflection_test))]
pub(crate) use reference::compare;
#[cfg(all(feature = "compiler-test", feature = "hosted"))]
pub(crate) mod argument_buffer;
#[cfg(feature = "hosted")]
mod metal;
#[cfg(feature = "hosted")]
mod objects;

use crate::llvm::{MAX_OPS, Module, ParseError, Value};
use crate::metadata::{
    ARRAY, FLOAT, FLOAT2X2, HALF, HALF2X2, POINTER, SAMPLER, SCALARS, STRUCT, TEXTURE,
};
use crate::storage::{Allocation, OutOfMemory, Storage};
use core::ffi::{c_char, c_int};
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Type {
    data_type: u32,
    element_type: u32,
    length: u32,
    stride: u32,
    element: *const Type,
    name: *const c_char,
    members: *const Member,
    member_count: u32,
    texture_type: u32,
    texel_type: u32,
    depth: c_int,
    access: u32,
    size: u32,
    align: u32,
    constant: c_int,
    argument_buffer: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Member {
    name: *const c_char,
    offset: u32,
    id: u32,
    ty: Type,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
enum Kind {
    #[default]
    Buffer,
    ThreadgroupMemory,
    Texture,
    Sampler,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Binding {
    kind: Kind,
    name: *const c_char,
    index: u32,
    count: u32,
    access: u32,
    used: c_int,
    constant: c_int,
    by_value: c_int,
    size: u32,
    align: u32,
    argument_buffer: c_int,
    ty: Type,
}

#[repr(C)]
#[derive(Default)]
struct Reflection {
    bindings: *mut Binding,
    count: u32,
    attributes: u32,
}

// The native declarations in air_reflect.h check these same offsets.
const _: () = {
    assert!(size_of::<Type>() == 80 && align_of::<Type>() == 8);
    assert!(offset_of!(Type, element) == 16);
    assert!(offset_of!(Type, members) == 32);
    assert!(offset_of!(Type, member_count) == 40);
    assert!(offset_of!(Type, argument_buffer) == 72);
    assert!(size_of::<Member>() == 96 && align_of::<Member>() == 8);
    assert!(offset_of!(Member, ty) == 16);
    assert!(size_of::<Binding>() == 136 && align_of::<Binding>() == 8);
    assert!(offset_of!(Binding, name) == 8);
    assert!(offset_of!(Binding, index) == 16);
    assert!(offset_of!(Binding, ty) == 56);
    assert!(size_of::<Reflection>() == 16 && align_of::<Reflection>() == 8);
    assert!(offset_of!(Reflection, count) == 8);
    assert!(offset_of!(Reflection, attributes) == 12);
};

enum Error {
    Bitcode,
    Metadata,
    Memory,
}

impl From<OutOfMemory> for Error {
    fn from(_: OutOfMemory) -> Self {
        Self::Memory
    }
}

impl From<ParseError> for Error {
    fn from(error: ParseError) -> Self {
        match error {
            ParseError::Memory => Self::Memory,
            ParseError::Bitcode => Self::Bitcode,
        }
    }
}

impl Error {
    fn message(&self) -> &'static [u8] {
        match self {
            Self::Bitcode => b"reflection: the function's AIR is not readable bitcode",
            Self::Metadata => b"reflection: no metadata for the function",
            Self::Memory => b"reflection: out of memory",
        }
    }
}

type Result<T> = core::result::Result<T, Error>;

fn numeric_type(name: &[u8]) -> u32 {
    let name = name.strip_prefix(b"packed_").unwrap_or(name);
    for &(prefix, base, _) in SCALARS {
        match name.strip_prefix(prefix) {
            Some([]) => return base,
            Some([width @ b'2'..=b'4']) => return base + u32::from(width - b'1'),
            Some([cols @ b'2'..=b'4', b'x', rows @ b'2'..=b'4'])
                if matches!(base, FLOAT | HALF) =>
            {
                let first_matrix = if base == FLOAT { FLOAT2X2 } else { HALF2X2 };
                return first_matrix + u32::from((cols - b'2') * 3 + (rows - b'2'));
            }
            _ => {}
        }
    }
    0
}

fn texture(name: &[u8]) -> Type {
    let name = name.strip_prefix(b"array<").unwrap_or(name);
    let (depth, name) = match name.strip_prefix(b"depth") {
        Some(rest) => (1, rest),
        None => (0, name.strip_prefix(b"texture").unwrap_or(name)),
    };
    let mut parts = name.splitn(2, |&b| b == b'<');
    let texture_type = match parts.next().unwrap_or_default() {
        b"1d_array" => 1,
        b"2d" => 2,
        b"2d_array" => 3,
        b"2d_ms" => 4,
        b"cube" => 5,
        b"cube_array" => 6,
        b"3d" => 7,
        b"2d_ms_array" => 8,
        b"_buffer" => 9,
        _ => 0, // 1d or an unknown spelling
    };
    let element = parts
        .next()
        .unwrap_or_default()
        .split(|b| matches!(b, b',' | b'>'))
        .next()
        .unwrap_or_default();
    Type {
        depth,
        texture_type,
        texel_type: numeric_type(&element[..element.len().min(15)]),
        ..Type::default()
    }
}

enum Input {
    Resource(Binding),
    Vertex(u32),
    Other(u32),
}

impl Storage {
    fn value(&self, name: &[u8], fields: Value<'_>, depth: u32) -> Result<Type> {
        if !fields.present() {
            return Ok(Type {
                data_type: numeric_type(name),
                ..Type::default()
            });
        }
        let mut ty = Type {
            data_type: STRUCT,
            name: self.string(name)?,
            ..Type::default()
        };
        if depth >= 16 {
            return Ok(ty);
        }
        let scratch = Storage::default();
        let mut ops = fields.operands(&scratch)?;
        if ops.is_empty() {
            return Ok(ty);
        }
        let Allocation(members) = self.array::<Member>(ops.len() / 5 + 1)?;
        let mut count = 0;
        while !ops.is_empty() {
            let mut nested = Value::default();
            while let [key, value, rest @ ..] = ops {
                let Some(key) = key.string() else { break };
                if key == b"air.struct_type_info" {
                    nested = *value;
                }
                ops = rest;
            }

            // An unrecognized layout leaves the entire struct without fields.
            let [offset, size, length, field_type, field_name, rest @ ..] = ops else {
                return Ok(ty);
            };
            let (Some(field_type), Some(field_name)) = (field_type.string(), field_name.string())
            else {
                return Ok(ty);
            };
            let mut member = Member {
                name: self.string(field_name)?,
                offset: offset.int(0) as u32,
                ty: self.value(field_type, nested, depth + 1)?,
                ..Member::default()
            };
            let length = length.int(0) as u32;
            if length != 0 {
                let element = self.element(member.ty)?;
                member.ty = Type {
                    data_type: ARRAY,
                    element_type: member.ty.data_type,
                    length,
                    stride: size.int(0) as u32,
                    element: if member.ty.data_type == STRUCT {
                        element
                    } else {
                        core::ptr::null()
                    },
                    ..Type::default()
                };
            }
            ops = rest;
            if let [key, argument, rest @ ..] = ops
                && key.string() == Some(b"air.indirect_argument")
            {
                self.argument(&mut member, *argument, depth + 1)?;
                ops = rest;
            }
            members[count] = member;
            count += 1;
        }
        ty.members = members.as_ptr();
        ty.member_count = count as u32;
        Ok(ty)
    }

    fn argument(&self, member: &mut Member, node: Value<'_>, depth: u32) -> Result<()> {
        if !node.is_node() {
            member.id = node.int(0) as u32;
            return Ok(());
        }
        let binding = match self.input(node, depth)? {
            Input::Resource(binding) => binding,
            Input::Vertex(index) | Input::Other(index) => {
                member.id = index;
                return Ok(());
            }
        };
        member.id = binding.index;
        let ty = match binding.kind {
            Kind::Texture => Type {
                data_type: TEXTURE,
                access: binding.access,
                ..binding.ty
            },
            Kind::Sampler => Type {
                data_type: SAMPLER,
                access: binding.access,
                ..Type::default()
            },
            Kind::Buffer | Kind::ThreadgroupMemory => Type {
                data_type: POINTER,
                element_type: binding.ty.data_type,
                element: self.element(binding.ty)?,
                access: binding.access,
                size: binding.size,
                align: binding.align,
                constant: binding.constant,
                argument_buffer: binding.argument_buffer,
                ..Type::default()
            },
        };
        member.ty = if binding.count > 1 {
            Type {
                data_type: ARRAY,
                element_type: ty.data_type,
                length: binding.count,
                element: self.element(ty)?,
                ..Type::default()
            }
        } else {
            ty
        };
        Ok(())
    }

    fn input(&self, node: Value<'_>, depth: u32) -> Result<Input> {
        let mut record = [Value::default(); MAX_OPS];
        let ops = node.record(&mut record);
        let Some(kind) = ops.get(1).and_then(|v| v.string()) else {
            return Ok(Input::Other(0));
        };
        let mut b = Binding {
            count: 1,
            used: 1,
            ..Binding::default()
        };
        let mut space = 0;
        let mut fields = Value::default();
        let mut type_name: &[u8] = b"";
        let mut name: &[u8] = b"";
        let mut tail = &ops[2..];
        while let Some((key, rest)) = tail.split_first() {
            tail = rest;
            let value = tail.first().copied().unwrap_or_default();
            match key.string().unwrap_or_default() {
                b"air.arg_unused" => b.used = 0,
                b"air.read_write" => b.access = 1,
                b"air.write" => b.access = 2,
                b"air.location_index" => {
                    b.index = value.int(0) as u32;
                    b.count = tail.get(1).map_or(1, |v| v.int(1) as u32);
                }
                b"air.address_space" => space = value.int(0),
                b"air.struct_type_info" => fields = value,
                b"air.arg_type_size" => b.size = value.int(0) as u32,
                b"air.arg_type_align_size" => b.align = value.int(0) as u32,
                key @ (b"air.arg_type_name" | b"air.arg_name") => {
                    if let Some(text) = value.string() {
                        if key == b"air.arg_type_name" {
                            type_name = text;
                        } else {
                            name = text;
                        }
                        tail = &tail[1..];
                    }
                }
                _ => {}
            }
        }
        match kind {
            b"air.buffer" | b"air.constant" | b"air.indirect_buffer" => {
                if space == 3 {
                    b.kind = Kind::ThreadgroupMemory;
                }
                b.by_value = c_int::from(kind == b"air.constant");
                b.argument_buffer = c_int::from(kind == b"air.indirect_buffer");
                b.constant = c_int::from(space == 2 || b.by_value != 0);
                if b.constant != 0 {
                    b.align = b.align.max(4);
                }
                b.ty = self.value(type_name, fields, depth)?;
            }
            b"air.texture" => {
                b.kind = Kind::Texture;
                b.ty = texture(type_name);
            }
            b"air.sampler" => b.kind = Kind::Sampler,
            b"air.vertex_input" => return Ok(Input::Vertex(b.index)),
            _ => return Ok(Input::Other(b.index)),
        }
        b.name = self.string(name)?;
        Ok(Input::Resource(b))
    }
}

fn reflect(bytes: &[u8], function: Option<&[u8]>, storage: &Storage) -> Result<Reflection> {
    let module = Module::parse(bytes)?;
    let scratch = Storage::default();
    for stage in [c"air.vertex", c"air.fragment", c"air.kernel"] {
        let functions = module.named(stage, &scratch)?;
        for entry in functions {
            let mut record = [Value::default(); MAX_OPS];
            let [value, _, inputs, ..] = entry.record(&mut record) else {
                continue;
            };
            let Some(name) = value.function_name() else {
                continue;
            };
            // As in air_reflect.c at 938813d3, a stage with one function needs no name match.
            if functions.len() > 1 && function.is_some_and(|wanted| wanted != name) {
                continue;
            }
            let inputs = inputs.operands(&scratch)?;
            let Allocation(bindings) = storage.array(inputs.len() + 1)?;
            let mut result = Reflection::default();
            for &input in inputs {
                match storage.input(input, 0)? {
                    Input::Resource(binding) => {
                        bindings[result.count as usize] = binding;
                        result.count += 1;
                    }
                    Input::Vertex(index) if index < 32 => result.attributes |= 1 << index,
                    _ => {}
                }
            }
            result.bindings = bindings.as_mut_ptr();
            return Ok(result);
        }
    }
    Err(Error::Metadata)
}
