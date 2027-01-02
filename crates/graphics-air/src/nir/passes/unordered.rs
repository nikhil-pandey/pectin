//! Ordered and unordered comparisons after V3D optimization from test_unordered.c.
use super::{Pass, Raw, Shader, pectin_test_compute};
use crate::air2nir::fcmp;
use crate::nir::fixture::{self, with_glsl};
use core::ptr::null_mut;

// LLVMRealPredicate values checked against the compiler headers in air2nir_passes.cpp.
const UEQ: u32 = 9;
const ONE: u32 = 6;
const UNO: u32 = 8;
const ORD: u32 = 7;

// SAFETY: Mesa accepts a null compilation context for this standalone pass.
// The test adapter uses Mesa's own instruction iterators and constant accessors.
unsafe extern "C" {
    fn v3d_optimize_nir(compiler: Raw, shader: Raw);
    fn pectin_test_replace_loads(builder: Raw, value: f32);
    fn pectin_test_store_constant(shader: Raw, result: &mut u64) -> bool;
    fn pectin_test_dump(shader: Raw);
}

fn check(predicate: u32, bits: u32, value: f32) -> bool {
    let mut root = null_mut();
    // SAFETY: The GLSL singleton is live. The name is static and root
    // receives a shader owned by this builder through the final inspection.
    let mut owner = unsafe {
        fixture::Shader::from_raw(pectin_test_compute(
            c"unordered comparison".as_ptr(),
            0,
            &mut root,
        ))
    };
    let b = owner.builder();
    let zero = b.imm_int(0);
    let x = b.load_ssbo(zero, zero, 1, 32, 4);
    let a = if bits == 16 { b.f2f16(x) } else { x };
    let v = b.fabs(b.fadd(a, a));
    let inf = b.imm_float_n(f64::INFINITY, bits);
    let result = fcmp(b, predicate, v, inf).expect("LLVM real predicate");
    // Use the scalar store that leaves the shader's writes_memory flag unchanged.
    b.atomic_store_ssbo(b.b2i32(result), b.imm_int(1), zero);

    // Optimize while the load is still unknown. Folding a known input first
    // would hide the regression this workload checks.
    let builder = b.0;
    // SAFETY: Emission has ended. No definition survives optimization.
    // The adapter resets the cursor before every replacement in this shader.
    unsafe {
        v3d_optimize_nir(null_mut(), root);
        pectin_test_replace_loads(builder, value);
    }
    Shader(root).optimize(Pass::Fold);
    let expected = match predicate {
        UEQ => !value.is_finite(),
        ONE => value.is_finite(),
        UNO => value.is_nan(),
        ORD => !value.is_nan(),
        _ => unreachable!(),
    };
    let mut actual = 0;
    // SAFETY: The shader is live and immutable and actual is writable.
    let constant = unsafe { pectin_test_store_constant(root, &mut actual) };
    if constant && actual == u64::from(expected) {
        return true;
    }
    std::eprintln!(
        "predicate {predicate}, f{bits}, input {value}, expected {}",
        u8::from(expected)
    );
    // SAFETY: The owner keeps the optimized shader live through the dump.
    unsafe { pectin_test_dump(root) };
    false
}

// SAFETY: The unordered workload supplies the executable's only entry point.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    with_glsl(|| {
        let values = [
            f32::NAN,
            -f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -0.0,
            1.0,
            -3.0,
        ];
        for bits in [16, 32] {
            for value in values {
                for predicate in [UEQ, ONE, UNO, ORD] {
                    if !check(predicate, bits, value) {
                        return 1;
                    }
                }
            }
        }
        std::println!("PASS ordered and unordered comparisons after V3D optimization");
        0
    })
}
