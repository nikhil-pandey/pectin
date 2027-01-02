//! Serialized NIR and option restoration from tests/graphics/test_unroll_nir.c.
use super::{Raw, Shader, ShaderPrefix, reference};
use crate::air2nir::unroll;
use crate::nir::fixture::{self, with_glsl};
use crate::nir::{Builder, Def, LocalType};
use core::marker::PhantomData;

#[repr(transparent)]
#[derive(Clone, Copy)]
struct Array<'a>(Raw, PhantomData<fn(&'a ()) -> &'a ()>);

unsafe extern "C" {
    fn pectin_test_array<'a>(builder: Builder<'a>) -> Array<'a>;
    fn pectin_test_store<'a>(
        builder: Builder<'a>,
        array: Array<'a>,
        index: Def<'a>,
        value: Def<'a>,
        read: Def<'a>,
        zero: Def<'a>,
    );
    fn nir_push_else(builder: Builder<'_>, node: Raw) -> Raw;
}

fn body<'a>(b: Builder<'a>, array: Array<'a>, depth: u32, flags: u32, limit: u64, i: Def<'a>) {
    if depth != 0 {
        let iter = b.local(LocalType::Uint, 1, c"iteration");
        b.store(iter, b.imm_int(0));
        b.loop_until(
            || {
                let step = b.load(iter);
                (b.uge_imm(step, limit), step)
            },
            |step| {
                body(b, array, depth - 1, flags, limit, step);
                b.store(iter, b.iadd_imm(step, 1));
            },
        );
        return;
    }
    let zero = b.imm_int(0);
    let tid = b.local_index();
    let access = || {
        let index = if flags & 4 != 0 {
            zero
        } else {
            b.iand_imm(i, 7)
        };
        let read = if flags & 8 != 0 { zero } else { index };
        // SAFETY: The scalar inputs and eight-word private array belong to
        // this compute shader. The mask bounds both variable indices.
        unsafe { pectin_test_store(b, array, index, tid, read, zero) };
    };
    if flags & 1 == 0 {
        access();
    } else {
        b.if_then(b.ieq_imm(tid, 0), || {
            if flags & 2 != 0 {
                // SAFETY: The current structured if has an empty then arm.
                // Mesa uses the innermost open branch when given a null node.
                unsafe { nir_push_else(b, core::ptr::null_mut()) };
            }
            access();
        });
    }
}

fn compare(depth: u32, flags: u32, limit: u64) -> Option<usize> {
    let mut original = fixture::Shader::compute(c"unroll", 8);
    let b = original.builder();
    // SAFETY: This builder has an exclusive compute entry point.
    let array = unsafe { pectin_test_array(b) };
    body(b, array, depth, flags, limit, b.local_index());
    let mut port = original.clone_for_unroll();
    let reference_root = original.shader();
    let shader = reference_root.cast::<ShaderPrefix>();
    // SAFETY: The original shader owns its options pointer. The reference
    // borrows one independent copy across the entire cleanup sequence.
    unsafe {
        let saved = (*shader).options;
        let mut more = *saved;
        reference::run(&mut Shader(reference_root), |limit| {
            if let Some(limit) = limit {
                more.max_unroll_iterations = limit;
                (*shader).options = &raw const more;
            } else {
                (*shader).options = saved;
            }
        });
    }
    unroll::run(&mut Shader(port.shader()));
    let expected = original.serialize(None)?;
    let actual = port.serialize(Some(c"after private array unrolling"))?;
    let matched = expected == actual;
    (port.has_v3d_options() && matched).then_some(expected.len())
}

// SAFETY: The unroll archive provides the executable's only entry point.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    with_glsl(|| {
        let mut cases = 0;
        let mut bytes = 0;
        for depth in 0..3 {
            for flags in 0..16 {
                if flags & 1 == 0 && flags & 2 != 0 {
                    continue;
                }
                for limit in [1, 3, 8, 64, 65] {
                    let Some(size) = compare(depth, flags, limit) else {
                        std::eprintln!("loop mismatch depth={depth} flags={flags} bound={limit}");
                        return 1;
                    };
                    cases += 1;
                    bytes += size;
                }
            }
        }
        std::println!("Matched {cases} private array shaders ({bytes} bytes)");
        0
    })
}
