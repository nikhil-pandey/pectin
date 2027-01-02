//! Independent checks from graphics/compiler/{air_reflect.c,air_metadata.h}
//! and tests/graphics/reflect/reflect_parity.c at 938813d3. Use the same
//! borrowed LLVM handles and arena as the decoder, with the original field
//! traversal, Metal numbers, selection rules and diagnostics.
#![deny(unsafe_code)]

use super::{
    Allocation, Binding, Error, Kind, Member, Module, Reflection, Result, Storage, Type, Value,
};
use core::ffi::CStr;
use core::ptr::null;

fn numeric(name: &[u8]) -> u32 {
    const NUMBERS: &[(&[u8], u32)] = &[
        (b"float", 3),
        (b"half", 16),
        (b"int", 29),
        (b"uint", 33),
        (b"short", 37),
        (b"ushort", 41),
        (b"char", 45),
        (b"uchar", 49),
        (b"bool", 53),
        (b"long", 81),
        (b"ulong", 85),
        (b"bfloat", 121),
    ];
    let name = name.strip_prefix(b"packed_").unwrap_or(name);
    for &(prefix, base) in NUMBERS {
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        if rest.is_empty() {
            return base;
        }
        if !(b'2'..=b'4').contains(&rest[0]) {
            continue;
        }
        if rest.len() == 1 {
            return base + u32::from(rest[0] - b'1');
        }
        if matches!(base, 3 | 16)
            && rest.len() == 3
            && rest[1] == b'x'
            && (b'2'..=b'4').contains(&rest[2])
        {
            let matrix = if base == 3 { 7 } else { 20 };
            return matrix + u32::from((rest[0] - b'2') * 3 + (rest[2] - b'2'));
        }
    }
    0
}

fn texture(mut name: &[u8]) -> Type {
    const SHAPES: &[&[u8]] = &[
        b"1d",
        b"1d_array",
        b"2d",
        b"2d_array",
        b"2d_ms",
        b"cube",
        b"cube_array",
        b"3d",
        b"2d_ms_array",
        b"_buffer",
    ];
    name = name.strip_prefix(b"array<").unwrap_or(name);
    let depth = name.starts_with(b"depth");
    name = name
        .strip_prefix(if depth {
            b"depth".as_slice()
        } else {
            b"texture"
        })
        .unwrap_or(name);
    let mut parts = name.splitn(2, |&byte| byte == b'<');
    let shape = parts.next().unwrap_or_default();
    let value = parts
        .next()
        .unwrap_or_default()
        .split(|byte| matches!(byte, b',' | b'>'))
        .next()
        .unwrap_or_default();
    Type {
        texture_type: SHAPES.iter().position(|&s| s == shape).unwrap_or(0) as u32,
        depth: depth.into(),
        texel_type: numeric(&value[..value.len().min(15)]),
        ..Type::default()
    }
}

fn field_type(memory: &Storage, name: &[u8], node: Value<'_>, depth: u32) -> Result<Type> {
    if !node.present() {
        return Ok(Type {
            data_type: numeric(name),
            ..Type::default()
        });
    }
    let mut ty = Type {
        data_type: 1,
        name: memory.string(name)?,
        ..Type::default()
    };
    if depth >= 16 || node.count() == 0 {
        return Ok(ty);
    }
    let ops = node.operands(memory)?;
    let Allocation(members) = memory.array::<Member>(ops.len() / 5 + 1)?;
    let mut count = 0;
    let mut i = 0;
    while i < ops.len() {
        let mut fields = Value::default();
        while i + 1 < ops.len() && ops[i].string().is_some() {
            if ops[i].string() == Some(b"air.struct_type_info") {
                fields = ops[i + 1];
            }
            i += 2;
        }
        // An incomplete or unknown layout hides all preceding members too.
        let [offset, size, length, field, label, ..] = &ops[i..] else {
            return Ok(ty);
        };
        let (Some(field), Some(label)) = (field.string(), label.string()) else {
            return Ok(ty);
        };
        let mut item = Member {
            name: memory.string(label)?,
            offset: offset.int(0) as u32,
            ..Member::default()
        };
        let length = length.int(0) as u32;
        let value = field_type(memory, field, fields, depth + 1)?;
        item.ty = if length == 0 {
            value
        } else {
            Type {
                data_type: 2,
                element_type: value.data_type,
                length,
                stride: size.int(0) as u32,
                element: if value.data_type == 1 {
                    memory.element(value)?
                } else {
                    null()
                },
                ..Type::default()
            }
        };
        i += 5;
        if i + 1 < ops.len() && ops[i].string() == Some(b"air.indirect_argument") {
            indirect(memory, &mut item, ops[i + 1], depth + 1)?;
            i += 2;
        }
        members[count] = item;
        count += 1;
    }
    ty.members = members.as_ptr();
    ty.member_count = count as u32;
    Ok(ty)
}

fn indirect(memory: &Storage, item: &mut Member, node: Value<'_>, depth: u32) -> Result<()> {
    if !node.is_node() {
        item.id = node.int(0) as u32;
        return Ok(());
    }
    let mut binding = Binding::default();
    let resource = input(memory, node, &mut binding, depth)?;
    item.id = binding.index;
    if !resource {
        return Ok(());
    }
    let mut ty = match binding.kind {
        Kind::Texture => Type {
            data_type: 58,
            access: binding.access,
            ..binding.ty
        },
        Kind::Sampler => Type {
            data_type: 59,
            access: binding.access,
            ..Type::default()
        },
        Kind::Buffer | Kind::ThreadgroupMemory => Type {
            data_type: 60,
            access: binding.access,
            element_type: binding.ty.data_type,
            element: memory.element(binding.ty)?,
            size: binding.size,
            align: binding.align,
            constant: binding.constant,
            argument_buffer: binding.argument_buffer,
            ..Type::default()
        },
    };
    if binding.count > 1 {
        ty = Type {
            data_type: 2,
            element_type: ty.data_type,
            length: binding.count,
            element: memory.element(ty)?,
            ..Type::default()
        };
    }
    item.ty = ty;
    Ok(())
}

fn input(memory: &Storage, node: Value<'_>, b: &mut Binding, depth: u32) -> Result<bool> {
    let ops = node.operands(memory)?;
    let ops = &ops[..ops.len().min(64)];
    let Some(kind) = ops.get(1).and_then(|v| v.string()) else {
        return Ok(false);
    };
    b.count = 1;
    b.used = 1;
    let mut fields = Value::default();
    let mut name = &b""[..];
    let mut ty = name;
    let mut space = 0;
    let mut i = 2;
    while i < ops.len() {
        let value = ops.get(i + 1).copied().unwrap_or_default();
        match ops[i].string() {
            Some(b"air.arg_unused") => b.used = 0,
            Some(b"air.read_write") => b.access = 1,
            Some(b"air.write") => b.access = 2,
            Some(b"air.location_index") => {
                b.index = value.int(0) as u32;
                b.count = ops.get(i + 2).map_or(1, |v| v.int(1) as u32);
            }
            Some(b"air.address_space") => space = value.int(0),
            Some(b"air.struct_type_info") => fields = value,
            Some(b"air.arg_type_size") => b.size = value.int(0) as u32,
            Some(b"air.arg_type_align_size") => b.align = value.int(0) as u32,
            Some(b"air.arg_type_name") if let Some(text) = value.string() => {
                ty = text;
                i += 1;
            }
            Some(b"air.arg_name") if let Some(text) = value.string() => {
                name = text;
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    b.argument_buffer = (kind == b"air.indirect_buffer").into();
    b.by_value = (kind == b"air.constant").into();
    if kind == b"air.buffer" || b.by_value != 0 || b.argument_buffer != 0 {
        b.kind = if space == 3 {
            Kind::ThreadgroupMemory
        } else {
            Kind::Buffer
        };
        b.constant = (space == 2 || b.by_value != 0).into();
        if b.constant != 0 && b.align < 4 {
            b.align = 4;
        }
        b.ty = field_type(memory, ty, fields, depth)?;
    } else if kind == b"air.texture" {
        b.kind = Kind::Texture;
        b.ty = texture(ty);
    } else if kind == b"air.sampler" {
        b.kind = Kind::Sampler;
    } else {
        return Ok(false);
    }
    b.name = memory.string(name)?;
    Ok(true)
}

fn expected(bytes: &[u8], name: Option<&CStr>, memory: &Storage) -> Result<Reflection> {
    let module = Module::parse(bytes)?;
    for stage in [c"air.vertex", c"air.fragment", c"air.kernel"] {
        let entries = module.named(stage, memory)?;
        for entry in entries {
            let ops = entry.operands(memory)?;
            if ops.len() < 3 {
                continue;
            }
            let Some(found) = ops[0].function_name() else {
                continue;
            };
            if entries.len() > 1 && name.is_some_and(|n| n.to_bytes() != found) {
                continue;
            }
            let inputs = ops[2].operands(memory)?;
            let Allocation(bindings) = memory.array::<Binding>(inputs.len() + 1)?;
            let mut count = 0;
            let mut attributes = 0;
            for &node in inputs {
                let mut binding = Binding::default();
                if input(memory, node, &mut binding, 0)? {
                    bindings[count] = binding;
                    count += 1;
                } else if binding.index < 32
                    && node.operands(memory)?.get(1).and_then(|o| o.string())
                        == Some(b"air.vertex_input")
                {
                    attributes |= 1 << binding.index;
                }
            }
            return Ok(Reflection {
                bindings: bindings.as_mut_ptr(),
                count: count as u32,
                attributes,
            });
        }
    }
    Err(Error::Metadata)
}

#[cfg(test)]
pub(crate) use inspection::compare;

fn diagnosis(tree: &Result<Reflection>, capacity: usize) -> [u8; 128] {
    let mut diagnostic = [0x5a; 128];
    assert!(capacity <= diagnostic.len());
    if let Err(error) = tree {
        let message: &[u8] = match error {
            Error::Bitcode => b"reflection: the function's AIR is not readable bitcode",
            Error::Metadata => b"reflection: no metadata for the function",
            Error::Memory => b"reflection: out of memory",
        };
        if capacity > 0 {
            let n = message.len().min(capacity - 1);
            diagnostic[..n].copy_from_slice(&message[..n]);
            diagnostic[n] = 0;
        }
    }
    diagnostic
}

#[allow(
    unsafe_code,
    reason = "Borrow the live pointer tree until the fixture releases its sole owner"
)]
mod inspection;
