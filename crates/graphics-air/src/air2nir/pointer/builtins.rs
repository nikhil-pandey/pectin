//! Memory builtins share the same lazy resolution of LLVM arguments and
//! report the shader side effects accumulated before any diagnostic.
use super::{GLOBAL, PRIVATE, atomic, memory, memory_kind};
use crate::air2nir::{analysis, number};
use crate::nir::{
    Builder, Def,
    memory_call::{Call, Lookup},
};
use core::ffi::CStr;

#[derive(Default)]
pub(crate) struct Effects<'a> {
    pub value: Option<Def<'a>>,
    pub writes_memory: bool,
    pub writes_addresses: bool,
}

pub(crate) enum Error {
    Other,
    Lookup,
    Message(&'static CStr),
}

use Error::Message;
const POINTER: Error = Message(c"%s with an unsupported pointer");
const VECTOR: Error = Message(c"%s with an unsupported vector type");
const COPY: Error = Message(c"%s not supported");

fn valid_load(kind: u32, n: u32, bits: u32) -> bool {
    matches!(n, 1..=5 | 8 | 16)
        && (matches!(bits, 8 | 16 | 32 | 64) || (bits == 1 && matches!(kind, PRIVATE | GLOBAL)))
}

fn vector<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    effects: &mut Effects<'a>,
    form: &[u8],
    store: bool,
) -> Result<(), Error> {
    let value = if store {
        Some(call.value(0)?.ok_or(POINTER)?)
    } else {
        None
    };
    let index = call
        .value(u32::from(store))?
        .filter(|d| d.components() == 1)
        .ok_or(POINTER)?;
    let ptr = call
        .address(u32::from(store) + 1)?
        .filter(|p| memory_kind(p.address.root.kind))
        .ok_or(POINTER)?;
    let ty = if store {
        call.operand(0).ok_or(POINTER)?
    } else {
        call.inst.value()
    };
    let ty = ty.value_type().ok_or(POINTER)?;
    let shape = analysis::shape(ty.scalar, call.int64)
        .filter(|s| s.supported())
        .ok_or(POINTER)?;
    let half = form.starts_with(b"_half.") || form.starts_with(b"a_half.");
    let bits = if half { 16 } else { shape.bits };
    let n = ty.components;
    if !store && !valid_load(ptr.address.root.kind, n, bits) {
        return Err(VECTOR);
    }
    // vloada_half3 steps over four halves, vload3 over three values.
    let lanes = if form.starts_with(b"a") && n == 3 {
        4
    } else {
        n
    };
    let step = lanes.wrapping_mul(bits) / 8;
    let at = b.imul_imm(b.u2u32(index), i64::from(step));
    if let Some(mut v) = value {
        if half {
            let round = form
                .windows(3)
                .position(|w| w == b".rt")
                .map_or(b'e', |i| form.get(i + 3).copied().unwrap_or_default());
            v = crate::math::round_half(b, v, round);
        }
        effects.writes_addresses = ptr.store(b, v, 0, Some(at), true).map_err(Message)?;
    } else {
        let value = ptr.load(b, n, bits, 0, Some(at)).map_err(|_| POINTER)?;
        effects.value = Some(if half { b.f2f32(value) } else { value });
    }
    Ok(())
}

// The first .p<space><type> suffix describes both sides of the copy.
// Three-lane vectors include a padding lane. Split 64-bit values into words.
fn copy_shape(name: &[u8]) -> Option<(u32, u32)> {
    let at = name.windows(6).position(|w| w == b"copy.p")?;
    let ty = name.get(at + 7..)?;
    let (width, scalar) = match ty.strip_prefix(b"v") {
        Some(rest) => number(rest)?,
        None => (1, ty),
    };
    let (bits, _) = number(scalar.get(1..)?)?;
    let width = if width == 3 { 4 } else { width };
    if bits == 64 {
        Some((width.checked_mul(2)?, 32))
    } else {
        Some((width, bits))
    }
}

pub(crate) fn emit<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    effects: &mut Effects<'a>,
) -> Result<(), Error> {
    let name = call.inst.callee_name();
    if let Some(form) = name.strip_prefix(b"air.vload") {
        return vector(b, call, effects, form, false);
    }
    if let Some(form) = name.strip_prefix(b"air.vstore") {
        return vector(b, call, effects, form, true);
    }
    if !name.starts_with(b"air.async_wg_") {
        return atomic::emit(b, call, effects);
    }

    let dest = call.address(0)?;
    let source = call.address(1)?;
    let count = call.value(2)?.filter(|d| d.components() == 1).ok_or(COPY)?;
    let stride = if name.starts_with(b"air.async_wg_strided_copy.") {
        Some(call.value(3)?.filter(|d| d.components() == 1).ok_or(COPY)?)
    } else {
        None
    };
    let dest = dest
        .filter(|p| memory_kind(p.address.root.kind))
        .ok_or(COPY)?;
    let source = source
        .filter(|p| memory_kind(p.address.root.kind))
        .ok_or(COPY)?;
    let (width, bits) = copy_shape(name).ok_or(COPY)?;
    if !valid_load(source.address.root.kind, width, bits) {
        return Err(COPY);
    }
    let written = memory::workgroup_copy(b, dest, source, count, stride, width, bits);
    effects.value = Some(b.imm_int(0)); // Consumed only by air.wait_wg_events.
    effects.writes_addresses = written.map_err(Message)?;
    Ok(())
}
