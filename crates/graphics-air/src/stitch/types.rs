//! AIR type records. The eight words are the Metal type, size, alignment,
//! element type, texture kind, zero, access or address space, and array length.

use super::{Blob, Error, MAX_OPS, Result, Value};
use crate::metadata::{
    ARRAY, FLOAT, FLOAT2X2, HALF, HALF2X2, POINTER, SAMPLER, SCALARS, STRUCT, TEXTURE,
};

fn tag(node: Value<'_>) -> Option<&[u8]> {
    let mut record = [Value::default(); MAX_OPS];
    node.record(&mut record).first()?.string()
}

fn scalar(tag: &[u8]) -> Option<u32> {
    let name = tag.strip_prefix(b"air.")?.strip_suffix(b"_type")?;
    SCALARS
        .iter()
        .find_map(|&(key, dt, _)| (key == name).then_some(dt))
}

fn numeric<'m>(ops: &[Value<'m>]) -> Result<'m, Option<u32>> {
    let Some(kind) = ops.first().and_then(|v| v.string()) else {
        return Ok(None);
    };
    match kind {
        b"air.vector_type" | b"air.packed_vector_type" if ops.len() >= 6 => {
            let element = tag(ops[4]).unwrap_or(b"?");
            let width = ops[5].int(0);
            match (scalar(element), width) {
                (Some(base), 2..=4) => Ok(Some(base + (width - 1) as u32)),
                _ => Err(Error::Vector(element, width)),
            }
        }
        b"air.matrix_type" if ops.len() >= 7 => {
            let element = tag(ops[4]).unwrap_or(b"?");
            let (cols, rows) = (ops[5].int(0), ops[6].int(0));
            let base = match (scalar(element), cols, rows) {
                (Some(FLOAT), 2..=4, 2..=4) => FLOAT2X2,
                (Some(HALF), 2..=4, 2..=4) => HALF2X2,
                _ => return Err(Error::Matrix(element, cols, rows)),
            };
            Ok(Some(base + ((cols - 2) * 3 + (rows - 2)) as u32))
        }
        _ => Ok(scalar(kind)),
    }
}

fn texture_kind(tag: &[u8]) -> Option<u32> {
    const DEPTH: u32 = 0x10000;
    Some(match tag {
        b"air.texture_1d_type" => 0,
        b"air.texture_1d_array_type" => 1,
        b"air.texture_2d_type" => 2,
        b"air.texture_2d_array_type" => 3,
        b"air.texture_2d_ms_type" => 4,
        b"air.texture_cube_type" => 5,
        b"air.texture_cube_array_type" => 6,
        b"air.texture_3d_type" => 7,
        b"air.texture_2d_ms_array_type" => 8,
        b"air.texture_buffer_1d_type" => 9,
        b"air.depth_2d_type" => DEPTH | 2,
        b"air.depth_2d_array_type" => DEPTH | 3,
        b"air.depth_2d_ms_type" => DEPTH | 4,
        b"air.depth_cube_type" => DEPTH | 5,
        b"air.depth_cube_array_type" => DEPTH | 6,
        b"air.depth_2d_ms_array_type" => DEPTH | 8,
        _ => return None,
    })
}

fn texture<'m>(ops: &[Value<'m>]) -> Result<'m, (u32, u32)> {
    let mut record = [Value::default(); MAX_OPS];
    let element = operand(ops, 4);
    let (Some(dt), Some(access)) = (
        numeric(element.record(&mut record))?,
        operand(ops, 5).string(),
    ) else {
        return Err(Error::Stitch(
            b"texture with unsupported element type or access",
        ));
    };
    let access = match access {
        b"sample" | b"read" => 0,
        b"read_write" => 1,
        b"write" => 2,
        _ => return Err(Error::Detail(b"texture access \"", access, b"\"")),
    };
    Ok((dt, access))
}

fn address_space(attributes: Value<'_>) -> u32 {
    let mut record = [Value::default(); MAX_OPS];
    for attribute in attributes.record(&mut record) {
        let mut fields = [Value::default(); MAX_OPS];
        if let [key, value, ..] = attribute.record(&mut fields)
            && key.string() == Some(b"air.address_space")
        {
            return value.int(0) as u32;
        }
    }
    0 // thread
}

fn operand<'m>(ops: &[Value<'m>], index: usize) -> Value<'m> {
    ops.get(index).copied().unwrap_or_default()
}

fn type_info<'m>(node: Value<'m>) -> Result<'m, ([u32; 8], Option<Value<'m>>)> {
    let mut record = [Value::default(); MAX_OPS];
    let ops = node.record(&mut record);
    let Some(kind) = operand(ops, 0).string() else {
        return Err(Error::Stitch(b"malformed type metadata"));
    };
    let size = operand(ops, 1).int(0) as u32;
    let align = operand(ops, 2).int(0) as u32;
    if let Some(dt) = numeric(ops)? {
        return Ok(([dt, size, align, 0, 0, 0, 0, 0], None));
    }
    if let Some(kind) = texture_kind(kind) {
        let (dt, access) = texture(ops)?;
        return Ok(([TEXTURE, 0, 0, dt, kind, 0, access, 0], None));
    }
    match kind {
        b"air.struct_type" => Ok(([STRUCT, size, align, 0, 0, 0, 0, 0], Some(node))),
        b"air.sampler_type" => Ok(([SAMPLER, 0, 0, 0, 0, 0, 0, 0], None)),
        // Metal reflects metal::array<T, N> arguments as MTLDataTypeNone.
        b"air.array_of_type" => Ok(([0; 8], None)),
        b"air.pointer_type" | b"air.lvalue_reference_type" => {
            // Pointer size, alignment and address space describe the pointee.
            let element = operand(ops, 4);
            let mut record = [Value::default(); MAX_OPS];
            let fields = element.record(&mut record);
            let name = operand(fields, 0).string().unwrap_or(b"an unknown type");
            let (dt, body) = if let Some(dt) = numeric(fields)? {
                (dt, None)
            } else if name == b"air.struct_type" {
                (STRUCT, Some(element))
            } else {
                return Err(Error::Detail(b"pointer to ", name, b""));
            };
            let size = operand(fields, 1).int(0) as u32;
            let align = operand(fields, 2).int(0) as u32;
            let space = address_space(operand(fields, 3));
            Ok(([POINTER, size, align, dt, 0, 0, space, 0], body))
        }
        b"air.array_type" => {
            let mut record = [Value::default(); MAX_OPS];
            let fields = operand(ops, 4).record(&mut record);
            let name = operand(fields, 0).string().unwrap_or(b"an unknown type");
            let length = operand(ops, 5).int(0) as u32;
            let (dt, kind, access) = if let Some(dt) = numeric(fields)? {
                (dt, 0, 0)
            } else if name == b"air.struct_type" {
                // Arrays of structs carry no member list.
                (STRUCT, 0, 0)
            } else if let Some(kind) = texture_kind(name) {
                let (_, access) = texture(fields)?;
                (TEXTURE, kind, access)
            } else {
                return Err(Error::Detail(b"array of ", name, b""));
            };
            Ok(([ARRAY, size, align, dt, kind, 0, access, length], None))
        }
        _ => Err(Error::Detail(b"unsupported AIR type ", kind, b"")),
    }
}

impl Blob {
    pub(super) fn write_type<'m>(&mut self, ty: Value<'m>, depth: usize) -> Result<'m, ()> {
        let (words, body) = type_info(ty)?;
        for word in words {
            self.word(word)?;
        }
        let Some(body) = body else {
            return Ok(());
        };
        if depth > 32 {
            return Err(Error::Stitch(b"structs nested too deeply"));
        }
        let mut record = [Value::default(); MAX_OPS];
        let ops = body.record(&mut record);
        let name = operand(ops, 4).string().unwrap_or_default();
        self.string(if depth == 0 { name } else { b"" })?;
        let fields = operand(ops, 5);
        if fields.count() > MAX_OPS {
            return Err(Error::Detail(b"struct ", name, b" has too many members"));
        }
        let mut members = [Value::default(); MAX_OPS];
        let members = fields.record(&mut members);
        self.word(members.len() as u32)?;
        for field in members {
            let mut values = [Value::default(); MAX_OPS];
            match field.record(&mut values) {
                [tag, offset, _, ty, name, ..] if tag.string() == Some(b"air.record_field") => {
                    self.string(name.string().unwrap_or_default())?;
                    self.word(offset.int(0) as u32)?;
                    self.word(u32::MAX)?;
                    self.write_type(*ty, depth + 1)?;
                }
                _ => return Err(Error::Stitch(b"malformed struct member")),
            }
        }
        Ok(())
    }
}
