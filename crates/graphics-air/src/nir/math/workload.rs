//! Serialized comparison from tests/graphics/test_math_nir.c at 72311229.
use super::{Builder, Def, control, reference};
use crate::math;
use crate::nir::fixture::{Shader, with_glsl};
use core::ffi::{CStr, c_void};
use std::vec::Vec;

mod cases;

unsafe extern "C" {
    fn pectin_math_flags_unchanged(shader: *mut c_void) -> bool;
}

#[derive(Clone, Copy, Debug)]
struct Probe {
    op: &'static CStr,
    count: usize,
    bits: u32,
    width: u32,
    precise: bool,
    signed: bool,
    unstructured: bool,
    to: u32,
    to_signed: bool,
    round: u8,
}

impl Probe {
    fn emit<'a>(
        self,
        b: Builder<'a>,
        a: &[Def<'a>],
        original: bool,
    ) -> (Option<Def<'a>>, Option<Def<'a>>) {
        let op = self.op.to_bytes();
        let result = match op {
            b"int_sat" => {
                if original {
                    reference::int_sat(b, a[0], self.signed, self.to_signed, self.to)
                } else {
                    math::int_sat(b, a[0], self.signed, self.to_signed, self.to)
                }
            }
            b"float_to_int" => {
                if original {
                    reference::float_to_int(b, a[0], self.round, self.to_signed, self.to)
                } else {
                    math::float_to_int(b, a[0], self.round, self.to_signed, self.to)
                }
            }
            b"round_half" => {
                if original {
                    reference::round_half(b, a[0], self.round)
                } else {
                    math::round_half(b, a[0], self.round)
                }
            }
            b"gamma_sign" => {
                if original {
                    reference::gamma_sign(b, a[0])
                } else {
                    math::gamma_sign(b, a[0])
                }
            }
            b"remquo" => {
                let (r, q) = if original {
                    reference::remainder(b, a[0], a[1])
                } else {
                    math::remainder(b, a[0], a[1])
                };
                return (Some(r), Some(q));
            }
            b"control" => {
                let cond = b.ilt_imm(a[0], 0);
                let test = || (cond, a[0]);
                let body = |x| {
                    b.ineg(x);
                };
                if original {
                    control::conditional(b, cond, || control::repeat(b, test, body));
                } else {
                    b.if_then(cond, || b.loop_until(test, body));
                }
                a[0]
            }
            _ => {
                let value = if original {
                    reference::emit(b, op, a, self.signed, self.precise)
                } else if self.precise {
                    math::precise_math(b, op, a)
                } else {
                    let used = math::operand_count(op, a.len());
                    math::math(b, op, &a[..used], self.signed)
                };
                return (value, None);
            }
        };
        (Some(result), None)
    }
}

impl Shader {
    fn build(&mut self, probe: Probe, original: bool) -> &[u8] {
        let b = self.builder();
        let args: Vec<_> = (0..probe.count)
            .map(|i| {
                let exponent = i == 1 && matches!(probe.op.to_bytes(), b"rootn" | b"pown");
                b.undef(probe.width, if exponent { 32 } else { probe.bits })
            })
            .collect();
        let (r, q) = probe.emit(b, &args, original);
        // SAFETY: The shader and saved initial flags both belong to this handle.
        let restored = unsafe { pectin_math_flags_unchanged(b.0) };
        assert!(restored, "{probe:?} changed caller FP flags");
        // Preserve the result identities, including partial lookup failures.
        for value in [r, q].into_iter().flatten() {
            b.ineg(value);
        }
        self.serialize(Some(probe.op))
            .unwrap_or_else(|| panic!("{probe:?} failed to serialize"))
    }
}

// SAFETY: This archive provides the sole process entry in the math workload.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    with_glsl(compare)
}

fn compare() -> i32 {
    let mut count = 0;
    let mut failed = false;
    cases::visit(|probe| {
        if failed {
            return;
        }
        let mut reference = Shader::fragment(c"math", probe.unstructured);
        let expected = reference.build(probe, true);
        let mut shader = Shader::fragment(c"math", probe.unstructured);
        let actual = shader.build(probe, false);
        if expected != actual {
            std::eprintln!(
                "{probe:?} NIR mismatch ({} vs {} bytes)",
                expected.len(),
                actual.len()
            );
            failed = true;
        }
        count += 1;
    });
    if failed {
        return 1;
    }
    std::println!("PASS {count} AIR math NIR comparisons");
    0
}
