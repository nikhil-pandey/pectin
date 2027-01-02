//! Arithmetic dispatch from graphics/compiler/air2nir.c at 802c3b6.
//! The original dispatch calls the same math, subgroup and intrinsic builders.
use super::{Builder, Def, diagnostic};
use crate::air2nir::{
    analysis,
    call::{self, Effects, Error, Output},
    intrinsic,
    pointer::{builtins, lower::Address, memory::Memory},
    simd,
};
use crate::llvm::{
    Value,
    ir::{Instruction, fixture_shape},
    pointer::Pointer,
};
use crate::math;
use crate::nir::{
    fixture::Shader,
    memory_call::{Call, Lookup},
    simd::{Blocks, State, Tile},
};
use std::{format, vec::Vec};

const SHARED: u32 = 4;
const NULL: u32 = 7;
const TEXTURE: u32 = 8;

struct Inputs<'a> {
    b: Builder<'a>,
    int64: bool,
    kind: u32,
    operands: Vec<usize>,
    destination: Option<Value<'a>>,
    offset: Option<Def<'a>>,
}

impl<'a> Inputs<'a> {
    fn plain(&mut self, value: Value<'a>) -> Def<'a> {
        self.operands.push(value.identity());
        let (ok, width, bits, _) = fixture_shape(value, self.int64);
        assert!(ok);
        self.b.input_undef(width, bits)
    }

    fn pointer_arg(&mut self, value: Value<'a>) {
        assert!(value.is_pointer());
        self.operands.push(value.identity());
        self.destination = Some(value);
        if self.kind == SHARED {
            self.offset = Some(self.b.imm_int(0));
        }
    }

    fn store(&mut self, value: Def<'a>) {
        assert_eq!(self.kind, SHARED);
        self.operands.push(self.destination.unwrap().identity());
        self.b.store_shared(value, self.offset.unwrap(), 4);
    }

    fn record_stores(&mut self) {
        unsafe extern "C" {
            fn pectin_test_shared_stores(offset: Def<'_>) -> usize;
        }
        if let Some(offset) = self.offset {
            // SAFETY: Mesa walks the uses of the live definition synchronously.
            // SIZE_MAX reports a use other than src[1] of a store_shared.
            let count = unsafe { pectin_test_shared_stores(offset) };
            assert_ne!(count, usize::MAX);
            self.operands.extend(core::iter::repeat_n(
                self.destination.unwrap().identity(),
                count,
            ));
        }
    }
}

impl<'a> Lookup<'a> for &mut Inputs<'a> {
    fn pointer(&mut self, value: Value<'a>) -> Result<Option<Memory<'a>>, builtins::Error> {
        self.pointer_arg(value);
        Ok(Some(Memory {
            address: Address {
                root: Pointer {
                    kind: self.kind,
                    ..Pointer::default()
                },
                offset: self.offset,
                nonnull: None,
                which: None,
            },
            array: None,
        }))
    }

    fn plain_value(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, builtins::Error> {
        Ok(Some(self.plain(value)))
    }
}

type ResultValue<'a> = Result<Option<Def<'a>>, Vec<u8>>;

fn reference<'a>(
    inst: Instruction<'a>,
    inputs: &mut Inputs<'a>,
    opencl: bool,
    tile: Option<Tile<'a, '_>>,
    subgroups: &mut bool,
) -> ResultValue<'a> {
    let b = inputs.b;
    let original = inst.callee_name();
    let count = inst.argument_count();
    let operand = |i| inst.operands().nth(i).unwrap();
    if count == 2
        && (original.starts_with(b"air.sincos.") || original.starts_with(b"air.fast_sincos."))
    {
        let x = inputs.plain(operand(0));
        inputs.pointer_arg(operand(1));
        if !matches!(inputs.kind, SHARED | NULL) {
            return Err(b"sincos with an unsupported cosine pointer".to_vec());
        }
        let mut sine = b.fsin(x);
        let mut cosine = b.fcos(x);
        if opencl && original.starts_with(b"air.sincos.") {
            sine = math::precise_math(b, b"sin", &[x]).unwrap();
            cosine = math::precise_math(b, b"cos", &[x]).unwrap();
        }
        if inputs.kind != NULL {
            inputs.store(cosine);
        }
        return Ok(Some(sine));
    }

    if count == 2 && (original.starts_with(b"air.modf.") || original.starts_with(b"air.fast_modf."))
    {
        let x = inputs.plain(operand(0));
        inputs.pointer_arg(operand(1));
        if !matches!(inputs.kind, SHARED | NULL) {
            return Err(b"modf with an unsupported integer-part pointer".to_vec());
        }
        let whole = b.ftrunc(x);
        if inputs.kind != NULL {
            inputs.store(whole);
        }
        return Ok(Some(b.fsub(x, whole)));
    }

    if original.starts_with(b"air.lgamma_r.") || original.starts_with(b"air.remquo.") {
        let x = inputs.plain(operand(0));
        let y = (count == 3).then(|| inputs.plain(operand(1)));
        inputs.pointer_arg(operand(count as usize - 1));
        if inputs.kind != SHARED {
            return Err([original, b" with an unsupported pointer"].concat());
        }
        let (primary, secondary) = if let Some(y) = y {
            math::remainder(b, x, y)
        } else {
            let value = math::math(b, b"lgamma", &[x], false).unwrap();
            (value, math::gamma_sign(b, x))
        };
        inputs.store(secondary);
        return Ok(Some(primary));
    }

    let args: Vec<_> = inst
        .operands()
        .take(count.min(4) as usize)
        .map(|v| inputs.plain(v))
        .collect();
    if opencl && matches!(count, 1 | 2) {
        let suffix = original.get(4..).unwrap_or_default();
        let end = suffix.iter().position(|&c| c == b'.').unwrap_or(0).min(31);
        if let Some(result) = math::precise_math(b, &suffix[..end], &args) {
            return Ok(Some(result));
        }
    }

    let compared_fast_root =
        original == b"air.fast_sqrt.f32" && analysis::sqrt_feeds_compare(inst.value());
    let mut name = original.to_vec();
    if original.starts_with(b"air.fast_") || original.starts_with(b"air.half_") {
        name.drain(4..9);
        name.truncate(95);
    } else if original.starts_with(b"air.native_") {
        name.drain(4..11);
        name.truncate(95);
    }
    let name = name.as_slice();
    let group = simd::Call {
        b,
        inst,
        args: &args,
        count,
        int64: inputs.int64,
    };
    match group.emit(name, tile, subgroups) {
        Ok(result) => return Ok(result),
        Err(simd::Status::Other) => {}
        Err(simd::Status::Missing) => {
            inputs.plain(operand(0));
            return Ok(None);
        }
        Err(simd::Status::Scratch) => {
            return Err(
                b"too many 32-wide SIMD-group operations (threadgroup memory for their lanes)"
                    .to_vec(),
            );
        }
        Err(simd::Status::Divergent) => {
            return Err([original,
                b" in control flow that not every thread of the threadgroup takes: 32-wide SIMD-groups \
                  (a tile function's) are emulated with threadgroup barriers"].concat());
        }
        Err(simd::Status::Barrier) => {
            return Err(b"simdgroup_barrier in control flow that not every thread of the threadgroup takes \
                        (32-wide SIMD-groups of a tile function)".to_vec());
        }
        Err(simd::Status::Unsupported) => {
            return Err([
                name,
                b" with 32-wide SIMD-groups (a tile function's) is not supported",
            ]
            .concat());
        }
    }
    if name == b"air.discard_fragment" {
        b.demote();
        return Ok(None);
    }
    let mask = if name.starts_with(b"llvm.is.fpclass.") && count >= 2 {
        operand(1).constant_uint().unwrap_or(0) as u32
    } else {
        0
    };
    let (ok, width, bits, _) = fixture_shape(inst.value(), inputs.int64);
    let info = intrinsic::Call {
        bits: if ok { bits } else { 32 },
        width,
        fpclass_mask: mask,
        compared_fast_root,
        opencl,
    };
    if let Some(d) = intrinsic::emit(b, name, &args, info) {
        Ok(Some(d))
    } else if name.starts_with(b"air.reverse_bits.") && !args.is_empty() {
        Err(format!("air.reverse_bits unsupported bit size {}", args[0].bits()).into_bytes())
    } else if name.starts_with(b"air.") {
        Err([b"AIR intrinsic ".as_slice(), name, b" not supported yet"].concat())
    } else {
        Err([
            b"call to non-inlined function ".as_slice(),
            &name[..name.len().min(60)],
        ]
        .concat())
    }
}

fn actual<'a>(
    inst: Instruction<'a>,
    inputs: &mut Inputs<'a>,
    opencl: bool,
    tile: Option<Tile<'a, '_>>,
    subgroups: &mut bool,
) -> ResultValue<'a> {
    let b = inputs.b;
    let mut call = Call {
        inst,
        count: inst.argument_count(),
        int64: inputs.int64,
        returns_void: false,
        lookup: inputs,
    };
    let mut effects = Effects {
        has_subgroups: false,
        normalized: [0; 96],
        store: Ok(false),
    };
    let result = call::emit(b, &mut call, opencl, tile, &mut effects);
    assert_eq!(effects.store, Ok(false));
    *subgroups = effects.has_subgroups;
    call.lookup.record_stores();
    match result {
        Ok(Output::Value(def)) => Ok(Some(def)),
        Ok(Output::Demote) => {
            b.demote();
            Ok(None)
        }
        Ok(Output::Barrier) | Err(Error::Lookup) => Ok(None),
        Err(Error::ReverseBits(bits)) => {
            Err(format!("air.reverse_bits unsupported bit size {bits}").into_bytes())
        }
        Err(Error::Message(message)) => {
            let normalized = effects.normalized.split(|&b| b == 0).next().unwrap();
            let name = if normalized.is_empty() {
                inst.callee_name()
            } else {
                normalized
            };
            Err(diagnostic(message.to_bytes(), name))
        }
    }
}

#[derive(PartialEq)]
struct Graph {
    operands: Vec<usize>,
    error: Vec<u8>,
    subgroups: bool,
    scratch: u32,
    bytes: Vec<u8>,
}

fn graph(inst: Instruction<'_>, mode: u32, expected: bool) -> Graph {
    let mut shader = Shader::simple(c"arithmetic", false, false);
    let b = shader.builder();
    let opencl = mode & 1 != 0;
    let mut inputs = Inputs {
        b,
        int64: matches!(mode, 1 | 4),
        kind: match mode {
            0 | 1 => SHARED,
            2 | 3 => NULL,
            _ => TEXTURE,
        },
        operands: Vec::new(),
        destination: None,
        offset: None,
    };
    let mut subgroups = false;
    let mut state = State::fixture(0, if mode == 5 { 48 * 1024 } else { 0 });
    let tile = (mode >= 2).then_some(Tile {
        state: &mut state,
        blocks: Blocks::Fixture(b, [None; 4]),
    });
    let result = if expected {
        reference(inst, &mut inputs, opencl, tile, &mut subgroups)
    } else {
        actual(inst, &mut inputs, opencl, tile, &mut subgroups)
    };
    if let Ok(Some(def)) = result {
        b.bit_not(def);
    }
    let mut error = result.err().unwrap_or_default();
    error.truncate(255);
    Graph {
        operands: inputs.operands,
        error,
        subgroups,
        scratch: state.scratch_bytes(),
        bytes: shader
            .serialize(None)
            .expect("serialize arithmetic")
            .to_vec(),
    }
}

pub(crate) fn compare(inst: Instruction<'_>) -> usize {
    for mode in 0..6 {
        assert!(
            graph(inst, mode, true) == graph(inst, mode, false),
            "Arithmetic call mismatch in mode {mode}, {}",
            inst.text()
        );
    }
    6
}
