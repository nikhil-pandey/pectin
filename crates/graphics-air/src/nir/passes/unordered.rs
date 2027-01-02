//! Ordered and unordered comparisons after V3D optimization from test_unordered.c.
use super::{Pass, Raw, Shader, pectin_test_compute};
use crate::air2nir::fcmp;
use crate::nir::fixture::{self, with_glsl};
use crate::nir::{
    Builder, Def,
    instruction::{
        implementation_instructions, nir_instr_def,
        probe::{intrinsic, pectin_air_load_ssbo, pectin_air_store_ssbo, source},
    },
    interface::pectin_air_inline_shader_get_entrypoint,
};
use core::ptr::null_mut;

// LLVMRealPredicate values checked against the compiler headers in air2nir_passes.cpp.
const UEQ: u32 = 9;
const ONE: u32 = 6;
const UNO: u32 = 8;
const ORD: u32 = 7;

// SAFETY: Mesa accepts a null compilation context for this standalone pass.
unsafe extern "C" {
    fn v3d_optimize_nir(compiler: Raw, shader: Raw);
    fn nir_def_rewrite_uses(value: Raw, replacement: Def<'_>);
    fn pectin_test_dump(shader: Raw);
}

fn replace_loads(builder: Builder<'_>, value: f32) {
    // SAFETY: The fixture finished optimization and retains its entry point.
    // Each load has a destination. Replacing its uses leaves all blocks live.
    unsafe {
        let entry = pectin_air_inline_shader_get_entrypoint(builder.shader_ptr());
        for raw in implementation_instructions(entry.cast()) {
            if let Some(op) = intrinsic(raw)
                && (*op).opcode == pectin_air_load_ssbo
            {
                (*builder.state()).cursor = super::pectin_air_inline_before_instr(raw);
                nir_def_rewrite_uses(nir_instr_def(raw), builder.imm_float_n(value.into(), 32));
            }
        }
    }
}

fn stored_constant(shader: &Shader) -> Option<u64> {
    let mut value = None;
    // SAFETY: Only SSBO stores have their scalar value source inspected.
    // As in the original check the last store determines the result.
    unsafe {
        let entry = pectin_air_inline_shader_get_entrypoint(shader.0);
        for raw in implementation_instructions(entry.cast()) {
            if let Some(op) = intrinsic(raw)
                && (*op).opcode == pectin_air_store_ssbo
            {
                value = source(op, 0).constant();
            }
        }
    }
    value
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
    // SAFETY: Emission has ended. No definition survives optimization.
    unsafe { v3d_optimize_nir(null_mut(), root) };
    replace_loads(owner.builder(), value);
    let mut shader = Shader(root);
    shader.optimize(Pass::Fold);
    let expected = match predicate {
        UEQ => !value.is_finite(),
        ONE => value.is_finite(),
        UNO => value.is_nan(),
        ORD => !value.is_nan(),
        _ => unreachable!(),
    };
    if stored_constant(&shader) == Some(u64::from(expected)) {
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
