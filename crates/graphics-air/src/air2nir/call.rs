//! Arithmetic calls left after resource, work-item and memory lowering.

use super::{analysis, intrinsic, pointer, simd};
use crate::llvm::Value;
use crate::math;
use crate::nir::{
    Builder, Def,
    memory_call::{Call, Lookup},
    simd::Tile,
};
use core::ffi::CStr;

pub(crate) enum Error {
    Lookup,
    Message(&'static CStr),
    ReverseBits(u32),
}

pub(crate) enum Output<'a> {
    Value(Def<'a>),
    Barrier,
    Demote,
}

pub(crate) struct Effects {
    pub has_subgroups: bool,
    pub normalized: [u8; 96],
    pub store: Result<bool, &'static CStr>,
}

enum Pair {
    SinCos { precise: bool },
    Modf,
    GammaOrRemainder,
}

impl Pair {
    fn parse(name: &[u8], count: u32, opencl: bool) -> Option<Self> {
        if count == 2 && (name.starts_with(b"air.sincos.") || name.starts_with(b"air.fast_sincos."))
        {
            Some(Self::SinCos {
                precise: opencl && name.starts_with(b"air.sincos."),
            })
        } else if count == 2
            && (name.starts_with(b"air.modf.") || name.starts_with(b"air.fast_modf."))
        {
            Some(Self::Modf)
        } else if name.starts_with(b"air.lgamma_r.") || name.starts_with(b"air.remquo.") {
            Some(Self::GammaOrRemainder)
        } else {
            None
        }
    }

    fn emit<'a>(
        self,
        b: Builder<'a>,
        call: &mut Call<'a, impl Lookup<'a>>,
        effects: &mut Effects,
    ) -> Result<Output<'a>, Error> {
        let x = operand(call, 0);
        let y = (call.count == 3).then(|| operand(call, 1));
        let index = call.count.checked_sub(1).ok_or(Error::Lookup)?;
        let destination = call
            .address(index)
            .map_err(|_| Error::Lookup)?
            .ok_or(Error::Lookup)?;
        // Finish all lookups before inspecting their results. Only sincos
        // and modf allow a null pointer to discard the second result.
        let x = x?;
        let y = y.transpose()?;
        let kind = destination.address.root.kind;
        let null = kind == pointer::NULL;
        if !pointer::memory_kind(kind) && (!null || matches!(self, Self::GammaOrRemainder)) {
            return Err(Error::Message(match self {
                Self::SinCos { .. } => c"sincos with an unsupported cosine pointer",
                Self::Modf => c"modf with an unsupported integer-part pointer",
                Self::GammaOrRemainder => c"%s with an unsupported pointer",
            }));
        }

        // Preserve the first store diagnostic without suppressing the
        // remaining arithmetic or the primary result on an invalid store.
        let mut store = |value| {
            if !null {
                effects.store = destination.store(b, value, 0, None, false);
            }
        };
        const MISSING: Error = Error::Message(c"internal: null result");
        let result = match self {
            Self::SinCos { precise } => {
                // Keep both native operations even when OpenCL replaces them.
                let (mut sine, mut cosine) = (b.fsin(x), b.fcos(x));
                if precise {
                    sine = math::precise_math(b, b"sin", &[x]).ok_or(MISSING)?;
                    cosine = math::precise_math(b, b"cos", &[x]).ok_or(MISSING)?;
                }
                store(cosine);
                sine
            }
            Self::Modf => {
                let whole = b.ftrunc(x);
                store(whole);
                b.fsub(x, whole)
            }
            Self::GammaOrRemainder => {
                let (value, second) = if let Some(y) = y {
                    math::remainder(b, x, y)
                } else {
                    (
                        math::math(b, b"lgamma", &[x], false).ok_or(MISSING)?,
                        math::gamma_sign(b, x),
                    )
                };
                store(second);
                value
            }
        };
        Ok(Output::Value(result))
    }
}

fn operand<'a>(call: &mut Call<'a, impl Lookup<'a>>, index: u32) -> Result<Def<'a>, Error> {
    // Mandatory arguments include the callee on a short call, matching LLVMGetOperand.
    let value = call
        .inst
        .operands()
        .nth(index as usize)
        .filter(|v| v.present())
        .ok_or(Error::Lookup)?;
    call.resolve(value)
        .map_err(|_| Error::Lookup)?
        .ok_or(Error::Lookup)
}

fn normalize<'s>(name: &'s [u8], buffer: &'s mut [u8; 96]) -> &'s [u8] {
    let Some(suffix) = name
        .strip_prefix(b"air.fast_")
        .or_else(|| name.strip_prefix(b"air.half_"))
        .or_else(|| name.strip_prefix(b"air.native_"))
    else {
        return name;
    };
    // Leave the final byte zero for the C diagnostic.
    let len = suffix.len().min(buffer.len() - 5);
    buffer[..4].copy_from_slice(b"air.");
    buffer[4..4 + len].copy_from_slice(&suffix[..len]);
    &buffer[..4 + len]
}

pub(crate) fn emit<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    opencl: bool,
    tile: Option<Tile<'a, '_>>,
    effects: &mut Effects,
) -> Result<Output<'a>, Error> {
    let name = call.inst.callee_name();
    let count = call.count;
    if let Some(pair) = Pair::parse(name, count, opencl) {
        return pair.emit(b, call, effects);
    }

    // The original dispatcher resolves at most four arguments, in order.
    let mut slots;
    let args: &[Def<'a>] = if count == 0 {
        &[]
    } else {
        let len = count.min(4) as usize;
        let mut inputs = [None; 4];
        for (i, slot) in inputs[..len].iter_mut().enumerate() {
            *slot = operand(call, i as u32).ok();
        }
        slots = [inputs[0].ok_or(Error::Lookup)?; 4];
        for (slot, input) in slots.iter_mut().zip(&inputs[..len]) {
            *slot = input.ok_or(Error::Lookup)?;
        }
        &slots[..len]
    };
    if opencl {
        let tail = name.get(4..).unwrap_or_default();
        let len = tail.iter().position(|&c| c == b'.').unwrap_or(0).min(31);
        if let Some(result) = math::precise_math(b, &tail[..len], args) {
            return Ok(Output::Value(result));
        }
    }
    // Only the scalar fast form gets the comparison-sensitive square root.
    let inst = call.inst;
    let compared_fast_root =
        name == b"air.fast_sqrt.f32" && analysis::sqrt_feeds_compare(inst.value());
    let name = normalize(name, &mut effects.normalized);
    let int64 = call.int64;
    let group = simd::Call {
        b,
        inst,
        args,
        count,
        int64,
    };
    match group.emit(name, tile, &mut effects.has_subgroups) {
        Ok(value) => return Ok(value.map_or(Output::Barrier, Output::Value)),
        Err(simd::Status::Other) => {}
        Err(simd::Status::Missing) => {
            // A zero-argument vote looked up the callee as operand zero.
            operand(call, 0)?;
            return Err(Error::Lookup);
        }
        Err(simd::Status::Scratch) => {
            return Err(Error::Message(
                c"too many 32-wide SIMD-group operations (threadgroup memory for their lanes)",
            ));
        }
        Err(simd::Status::Divergent) => {
            // Report the original callee, including any fast/half/native prefix.
            effects.normalized[0] = 0;
            return Err(Error::Message(
                c"%s in control flow that not every thread of the threadgroup takes: 32-wide SIMD-groups \
                  (a tile function's) are emulated with threadgroup barriers",
            ));
        }
        Err(simd::Status::Barrier) => {
            return Err(Error::Message(
                c"simdgroup_barrier in control flow that not every thread of the threadgroup takes \
                  (32-wide SIMD-groups of a tile function)",
            ));
        }
        Err(simd::Status::Unsupported) => {
            return Err(Error::Message(
                c"%s with 32-wide SIMD-groups (a tile function's) is not supported",
            ));
        }
        #[cfg(feature = "comparison")]
        Err(simd::Status::Handled) => return Ok(Output::Barrier),
    }

    if name == b"air.discard_fragment" {
        return Ok(Output::Demote);
    }
    let fpclass_mask = if name.starts_with(b"llvm.is.fpclass.") {
        call.operand(1).and_then(Value::constant_uint).unwrap_or(0) as u32
    } else {
        0
    };
    let ty = inst.result_type();
    let bits = analysis::shape(ty.scalar, int64)
        .filter(|s| s.supported())
        .map_or(32, |s| s.bits);
    let info = intrinsic::Call {
        bits,
        width: ty.components,
        fpclass_mask,
        compared_fast_root,
        opencl,
    };
    if let Some(value) = intrinsic::emit(b, name, args, info) {
        Ok(Output::Value(value))
    } else if name.starts_with(b"air.reverse_bits.") && !args.is_empty() {
        Err(Error::ReverseBits(args[0].bits()))
    } else if name.starts_with(b"air.") {
        Err(Error::Message(c"AIR intrinsic %s not supported yet"))
    } else {
        Err(Error::Message(c"call to non-inlined function %.60s"))
    }
}
