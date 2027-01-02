//! Serialized comparison from tests/graphics/test_math_nir.c at 72311229.
use super::{Builder, Def, PhantomData, control, reference};
use crate::math;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::NonNull;
use core::slice;
use std::vec::Vec;

mod cases;

// SAFETY: Mesa owns the singleton. The test section of air_math_abi.c owns
// the builder and the serialized bytes until pectin_math_finish.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn pectin_math_shader(unstructured: bool) -> *mut c_void;
    fn pectin_math_flags_unchanged(shader: *mut c_void) -> bool;
    fn pectin_math_serialize(
        shader: *mut c_void,
        op: *const c_char,
        length: &mut usize,
    ) -> *const u8;
    fn pectin_math_finish(shader: *mut c_void);
}

struct Shader(NonNull<c_void>);

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: This is the only owner. All borrows have ended.
        unsafe { pectin_math_finish(self.0.as_ptr()) };
    }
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
    fn new(probe: Probe) -> Self {
        // SAFETY: The comparison holds the GLSL singleton throughout both builds.
        let raw = unsafe { pectin_math_shader(probe.unstructured) };
        Self(NonNull::new(raw).expect("Mesa math shader"))
    }

    fn build(&mut self, probe: Probe, original: bool) -> &[u8] {
        let raw = self.0.as_ptr();
        let b = Builder(raw, PhantomData);
        let args: Vec<_> = (0..probe.count)
            .map(|i| {
                let exponent = i == 1 && matches!(probe.op.to_bytes(), b"rootn" | b"pown");
                b.undef(probe.width, if exponent { 32 } else { probe.bits })
            })
            .collect();
        let (r, q) = probe.emit(b, &args, original);
        // SAFETY: The shader and saved initial flags both belong to this handle.
        let restored = unsafe { pectin_math_flags_unchanged(raw) };
        assert!(restored, "{probe:?} changed caller FP flags");
        // Preserve the result identities, including partial lookup failures.
        for value in [r, q].into_iter().flatten() {
            b.ineg(value);
        }
        let mut len = 0;
        // SAFETY: The op is static, len is exclusive and the builder is live.
        let bytes = unsafe { pectin_math_serialize(raw, probe.op.as_ptr(), &mut len) };
        assert!(
            !bytes.is_null() && len != 0 && len <= isize::MAX as usize,
            "{probe:?} failed to serialize"
        );
        // SAFETY: Mesa filled len bytes in its blob. The exclusive borrow of
        // self prevents another serialization or destruction while borrowed.
        unsafe { slice::from_raw_parts(bytes, len) }
    }
}

// SAFETY: This archive provides the sole process entry in the math workload.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    // SAFETY: Pair the singleton acquisition with a release after all builders drop.
    unsafe { glsl_type_singleton_init_or_ref() };
    let mut count = 0;
    let mut failed = false;
    cases::visit(|probe| {
        if failed {
            return;
        }
        let mut reference = Shader::new(probe);
        let expected = reference.build(probe, true);
        let mut shader = Shader::new(probe);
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
    // SAFETY: Neither the probe nor the visitor retains a shader or a blob.
    unsafe { glsl_type_singleton_decref() };
    if failed {
        return 1;
    }
    std::println!("PASS {count} AIR math NIR comparisons");
    0
}
