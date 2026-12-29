//! Metal atomics on V3D 7.1. The TMU provides integer operations. Floating
//! add and subtract retry the update with an integer compare-exchange.

use super::builtins::{Effects, Error};
use super::{GLOBAL, NULL, PRIVATE, SHARED, SSBO, UBO, memory::Memory, memory_kind};
use crate::air2nir::analysis;
use crate::nir::{
    Builder, Def, LocalType,
    atomic::Operation,
    memory_call::{Call, Lookup},
};
use Error::Message;

const BAD_POINTER: Error = Message(c"atomic %s on unsupported pointer");
const BAD_LOAD: Error = Message(c"atomic load of unsupported type: %s");
const BAD_OPERAND: Error = Message(c"atomic %s with unsupported operand");

// Unlike ordinary memory operations, device atomic accesses to a buffer
// supplied as a constant pointer still use the SSBO intrinsics.
#[derive(Clone, Copy)]
enum Location<'a> {
    Shared(Def<'a>),
    Global(Def<'a>),
    Buffer(i32, Def<'a>),
}

impl<'a> Location<'a> {
    fn new(ptr: Memory<'a>) -> Result<Self, Error> {
        let offset = ptr.address.offset.ok_or(BAD_POINTER)?;
        let root = ptr.address.root;
        match root.kind {
            SHARED => Ok(Self::Shared(offset)),
            GLOBAL => Ok(Self::Global(offset)),
            SSBO | UBO => Ok(Self::Buffer(root.resource as i32, offset)),
            _ => Err(BAD_POINTER),
        }
    }

    fn load(self, b: Builder<'a>) -> Def<'a> {
        match self {
            Self::Shared(off) => b.load_shared(off, 1, 32, 4),
            Self::Global(off) => b.load_global(b.vector(&[off, b.imm_int(0)]), 1, 32, 4),
            Self::Buffer(slot, off) => b.load_ssbo(b.imm_int(slot), off, 1, 32, 4),
        }
    }

    fn swap(self, b: Builder<'a>, expected: Def<'a>, desired: Def<'a>) -> Def<'a> {
        match self {
            Self::Shared(off) => b.swap_shared(off, expected, desired),
            Self::Global(off) => b.swap_global(b.vector(&[off, b.imm_int(0)]), expected, desired),
            Self::Buffer(slot, off) => b.swap_ssbo(b.imm_int(slot), off, expected, desired),
        }
    }

    fn update(self, b: Builder<'a>, op: Operation, value: Def<'a>) -> Def<'a> {
        match self {
            Self::Shared(off) => b.atomic_shared(off, value, op),
            Self::Global(off) => b.atomic_global(b.vector(&[off, b.imm_int(0)]), value, op),
            Self::Buffer(slot, off) => b.atomic_ssbo(b.imm_int(slot), off, value, op),
        }
    }

    fn add_float(self, b: Builder<'a>, delta: Def<'a>) -> Def<'a> {
        let previous = b.local(LocalType::Uint, 1, c"fatom_old");
        b.store(previous, self.load(b));
        b.atomic_retry(|| {
            let current = b.load(previous);
            let observed = self.swap(b, current, b.fadd(current, delta));
            b.store(previous, observed);
            b.ieq(observed, current)
        });
        b.load(previous)
    }
}

fn compare_exchange<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    location: Location<'a>,
    effects: &mut Effects<'a>,
) -> Result<(), Error> {
    if call.count < 3 {
        return Err(Message(c"atomic %s missing operands"));
    }
    // Resolve both before inspecting either result, preserving lookup diagnostics.
    let expected = call.address(1);
    let desired = call.value(2)?;
    let expected = expected?.ok_or(BAD_OPERAND)?;
    let desired = desired.ok_or(BAD_OPERAND)?;
    let p = expected.address;
    if !memory_kind(p.root.kind)
        || p.nonnull.is_some()
        || p.root.candidates != 0
        || desired.bits() != 32
    {
        return Err(BAD_OPERAND);
    }
    let value = if p.root.kind == PRIVATE {
        expected.load(b, 1, 32, 4, None).map_err(Message)?
    } else {
        Location::new(expected)?.load(b)
    };
    let old = location.swap(b, value, desired);
    effects.writes_memory = !matches!(location, Location::Shared(_));
    let ok = b.ieq(old, value);
    effects.value = Some(ok.def());
    // Metal writes the observed word back to *expected on failure.
    effects.writes_addresses |= expected
        .store(b, b.bcsel(ok, value, old), 4, None, false)
        .map_err(Message)?;
    Ok(())
}

fn modify<'a>(
    b: Builder<'a>,
    location: Location<'a>,
    name: &[u8],
    value: Def<'a>,
) -> Result<Def<'a>, Error> {
    use Operation::*;
    let op = match name {
        s if s.starts_with(b"add.f32") => return Ok(location.add_float(b, value)),
        s if s.starts_with(b"sub.f32") => return Ok(location.add_float(b, b.fneg(value))),
        s if s.starts_with(b"add.") => Add,
        s if s.starts_with(b"sub.") => return Ok(location.update(b, Add, b.ineg(value))),
        s if s.starts_with(b"min.s.") => SignedMin,
        s if s.starts_with(b"min.u.") => UnsignedMin,
        s if s.starts_with(b"max.s.") => SignedMax,
        s if s.starts_with(b"max.u.") => UnsignedMax,
        s if s.starts_with(b"and.") => And,
        s if s.starts_with(b"or.") => Or,
        s if s.starts_with(b"xor.") => Xor,
        s if s.starts_with(b"xchg.") => Exchange,
        _ => return Err(Message(c"atomic intrinsic %s not supported yet")),
    };
    Ok(location.update(b, op, value))
}

pub(crate) fn emit<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    effects: &mut Effects<'a>,
) -> Result<(), Error> {
    let name = call.inst.callee_name();
    let (local, op) = if let Some(op) = name.strip_prefix(b"air.atomic.local.") {
        (true, op)
    } else if let Some(op) = name.strip_prefix(b"air.atomic.global.") {
        (false, op)
    } else {
        return Err(Error::Other);
    };
    let ptr = call.address(0)?.ok_or(BAD_POINTER)?;
    let p = ptr.address;
    let valid = if local {
        p.root.kind == SHARED
    } else {
        matches!(p.root.kind, SSBO | UBO | GLOBAL | NULL)
    };
    if !valid {
        return Err(BAD_POINTER);
    }
    if p.nonnull.is_some() {
        return Err(Message(c"atomic %s through a pointer that may be null"));
    }
    if p.root.candidates != 0 {
        return Err(Message(
            c"atomic %s through a pointer into one of several buffers",
        ));
    }
    let load = op.starts_with(b"load.");
    if p.root.kind == GLOBAL && !load {
        if !b.compute() {
            return Err(Message(
                c"atomic %s through a pointer from an argument buffer outside a kernel",
            ));
        }
        effects.writes_addresses = true;
    }
    if p.root.kind == NULL {
        if !call.returns_void {
            let ty = call.inst.value().value_type().ok_or(BAD_LOAD)?;
            let bits = analysis::shape(ty.scalar, call.int64).map_or(32, |shape| shape.bits);
            if !matches!(ty.components, 1..=5 | 8 | 16) || !matches!(bits, 1 | 8 | 16 | 32 | 64) {
                return Err(BAD_LOAD);
            }
            effects.value = Some(b.imm_zero(ty.components, bits));
        }
        return Ok(());
    }

    let location = Location::new(ptr)?;
    if load {
        let ty = call.inst.value().value_type().ok_or(BAD_LOAD)?;
        let shape = analysis::shape(ty.scalar, call.int64).ok_or(BAD_LOAD)?;
        if ty.components != 1 || shape.bits != 32 {
            return Err(BAD_LOAD);
        }
        effects.value = Some(location.load(b));
    } else if op.starts_with(b"store.") {
        let Some(value) = call.value(1)?.filter(|v| v.bits() == 32) else {
            return Err(Message(c"atomic store of unsupported value: %s"));
        };
        if let Location::Buffer(slot, off) = location {
            b.atomic_store_ssbo(value, b.imm_int(slot), off);
            effects.writes_memory = true;
        } else {
            effects.writes_addresses |= ptr.store(b, value, 4, None, false).map_err(Message)?;
        }
    } else if op.starts_with(b"cmpxchg.") {
        compare_exchange(b, call, location, effects)?;
    } else {
        let Some(value) = call
            .value(1)?
            .filter(|v| v.bits() == 32 && v.components() == 1)
        else {
            return Err(Message(c"atomic %s only 32-bit scalar supported"));
        };
        effects.value = Some(modify(b, location, op, value)?);
        effects.writes_memory = !local;
    }
    Ok(())
}
