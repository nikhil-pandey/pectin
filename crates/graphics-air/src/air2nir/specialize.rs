//! AIR exposes function constants as externally initialized FC_INIT globals.
//! Give LLVM's globalopt concrete initializers, predicates and constructor
//! casts so it can evaluate air.static_init and fold dead shader branches.

use crate::llvm::{
    MAX_OPS, Value,
    ir::{
        Scalar,
        specialize::{Constants, Shader, Unsupported},
    },
};
use crate::stitch::constants::{LIMIT, WIDTH};

pub(crate) enum Error {
    Limit(u32),
    Malformed,
    Index(i64),
    Unsupported(Unsupported),
}

pub(crate) fn apply(
    shader: &mut Shader<'_>,
    values: Option<&Constants>,
    declared: &mut [u64; LIMIT / 64],
) -> Result<(), Error> {
    shader.globals(c"air.function_constants", |mut global| {
        let index = global.index();
        if !(0..LIMIT as i64).contains(&index) {
            return Err(Error::Index(index));
        }
        let index = index as usize;
        declared[index / 64] |= 1 << (index % 64);
        let bytes = values.and_then(|v| v.get(index));
        global.initialize(bytes.unwrap_or(&[0; WIDTH]))?;
        global.replace_defined(bytes.is_some());
        Ok(())
    })?;
    shader.rewrite_calls();
    Ok(())
}

fn half_to_float(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10) & 31;
    let mantissa = bits & 1023;
    let magnitude = match exponent {
        0 => (f32::from(mantissa) / 16_777_216.0).to_bits(),
        31 => 0x7f80_0000 | (u32::from(mantissa) << 13),
        _ => ((exponent + 112) << 23) | (u32::from(mantissa) << 13),
    };
    f32::from_bits(sign | magnitude)
}

#[derive(Clone, Copy)]
pub(crate) enum Number {
    Integer(u64),
    Real(f32),
}

// A scalar integer consumes at most eight bytes, even when its LLVM type
// is wider. Arrays and fixed vectors use the full element width as stride.
pub(crate) fn decode(
    scalar: Scalar,
    count: Option<usize>,
    raw: &[u8; WIDTH],
) -> Option<[Number; WIDTH]> {
    let stride = match scalar {
        Scalar::Integer(bits) => bits.div_ceil(8) as usize,
        Scalar::Half => 2,
        Scalar::Float => 4,
        _ => return None,
    };
    if stride == 0 || count.is_some_and(|n| n > WIDTH / stride) {
        return None;
    }
    let mut values = [Number::Integer(0); WIDTH];
    for (lane, value) in values[..count.unwrap_or(1)].iter_mut().enumerate() {
        let bytes = &raw[lane * stride..];
        *value = match scalar {
            Scalar::Integer(bits) => {
                let mut word = [0; 8];
                let n = stride.min(8);
                word[..n].copy_from_slice(&bytes[..n]);
                let v = u64::from_le_bytes(word);
                Number::Integer(if bits == 1 { v & 1 } else { v })
            }
            Scalar::Half => Number::Real(half_to_float(u16::from_le_bytes([bytes[0], bytes[1]]))),
            Scalar::Float => Number::Real(f32::from_le_bytes(bytes[..4].try_into().ok()?)),
            _ => return None,
        };
    }
    Some(values)
}

pub(crate) const DEFINED: &[u8] = b"air.is_function_constant_defined";
pub(crate) const NORMALIZE: &[u8] = b"air.normalize_function_constant_predicate";
pub(crate) const CONSTRUCTOR: &[u8] = b"air.static_init";

pub(crate) enum Cast {
    Normalize,
    Float,
    SignedToFloat,
    UnsignedToFloat,
    FloatToSigned,
    FloatToUnsigned,
    Integer { signed: bool },
}

// air.convert.<destination kind>.<type>.<source kind>.<type>
pub(crate) fn cast(name: &[u8]) -> Option<Cast> {
    if !name.starts_with(b"air.convert.") || name.len() <= 16 {
        return None;
    }
    let suffix = &name[14..];
    let source = *suffix.get(suffix.iter().position(|&c| c == b'.')? + 1)?;
    Some(match (name[12], source) {
        (b'f', b'f') => Cast::Float,
        (b'f', b's') => Cast::SignedToFloat,
        (b'f', b'u') => Cast::UnsignedToFloat,
        (b's', b'f') => Cast::FloatToSigned,
        (b'u', b'f') => Cast::FloatToUnsigned,
        (b's' | b'u', b's' | b'u') => Cast::Integer {
            signed: source == b's',
        },
        _ => return None,
    })
}

// Metadata entries are { [index,] "air.function_constant", !{ptr @pred,
// type, name}, kind, ... }. Only a true predicate removes the two fields.
pub(crate) fn predicate(ops: &mut [Value<'_>], at: usize) -> Option<(bool, usize)> {
    if ops.len() <= at + 2 || ops[at].string() != Some(b"air.function_constant") {
        return Some((true, ops.len()));
    }
    let mut record = [Value::default(); MAX_OPS];
    let pred = ops[at + 1].record(&mut record).first()?.initializer()?;
    if pred.constant_uint()? == 0 {
        return Some((false, ops.len()));
    }
    ops.copy_within(at + 2.., at);
    Some((true, ops.len() - 2))
}

// Metal stores computed color indices in globals initialized by air.static_init.
// After globalopt the initializer is the index used by the signature.
pub(crate) fn integer_expression(value: Value<'_>) -> Option<i64> {
    value.integer().or_else(|| value.initializer()?.integer())
}
