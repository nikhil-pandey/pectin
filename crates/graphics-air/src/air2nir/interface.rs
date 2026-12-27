//! Decode the Metal argument and return records before Mesa creates I/O
//! variables. LLVM can supply longer records than the Metal ABI consumes.

use super::specialize::{integer_expression, predicate};
use crate::llvm::{MAX_OPS, Value};

#[repr(C)]
#[derive(Default)]
pub(crate) struct Binding<'m> {
    pub kind: Value<'m>,
    pub detail: Value<'m>,
    pub members: Value<'m>,
    pub address_space: i64,
    pub target: i64,
    pub clip_count: i64,
    pub index: u32,
    pub location: u32,
    pub size: u32,
    pub present: bool,
    pub uniform: bool,
    pub unused: bool,
    pub flat: bool,
    pub linear: bool,
    pub centroid: bool,
    pub sample: bool,
    pub second_source: bool,
    pub any_depth: bool,
    pub has_space: bool,
    pub has_clip_count: bool,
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
pub(crate) fn per_sample(args: Value<'_>) -> bool {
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
            result.has_clip_count = true;
            result.clip_count = size.int(0);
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
        result.has_space = true;
        result.address_space = space.int(0);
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

#[repr(C)]
pub(crate) struct TileError {
    pub target: i64,
    pub offset: i64,
    pub index: u32,
}

pub(crate) fn tile_members(
    members: Value<'_>,
    offsets: &mut [u32; 8],
    targets: &mut [u32; 8],
    count: &mut u32,
    mask: &mut u32,
) -> Result<(), TileError> {
    let mut storage = [Value::default(); MAX_OPS];
    let fields = members.record(&mut storage);
    for (index, pair) in fields.windows(2).enumerate() {
        if pair[0].string() != Some(b"air.render_target") {
            continue;
        }
        // A member tuple starts five operands before its render-target tag.
        let offset = index.checked_sub(5).map_or(-1, |i| fields[i].int(-1));
        let target = pair[1].int(-1);
        if offset < 0 || !(0..8).contains(&target) || *count >= 8 {
            return Err(TileError {
                target,
                offset,
                index: index as u32,
            });
        }
        offsets[*count as usize] = offset as u32;
        targets[*count as usize] = target as u32;
        *count += 1;
        *mask |= 1 << target;
    }
    Ok(())
}
