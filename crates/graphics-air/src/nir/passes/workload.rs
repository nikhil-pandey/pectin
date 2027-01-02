//! Serialized NIR and option restoration from tests/graphics/test_unroll_nir.c.
use super::{Raw, Shader, pectin_test_compute, reference};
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
    fn pectin_test_clone(original: Raw, port: &mut Raw) -> Raw;
    fn pectin_test_limit(builder: Raw, limit: u32);
    fn pectin_test_v3d_options(builder: Raw) -> bool;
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
    let mut reference_root = core::ptr::null_mut();
    // SAFETY: The singleton is live, the name is static and the returned
    // builder owns the compute entry point written to reference_root.
    let mut original = unsafe {
        fixture::Shader::from_raw(pectin_test_compute(
            c"unroll".as_ptr(),
            8,
            &mut reference_root,
        ))
    };
    let b = original.builder();
    // SAFETY: This builder has an exclusive compute entry point.
    let array = unsafe { pectin_test_array(b) };
    body(b, array, depth, flags, limit, b.local_index());
    let mut port_root = core::ptr::null_mut();
    let raw = b.0;
    // SAFETY: Emission has ended. The clone owns a separate Mesa allocation.
    // Both roots remain live through all passes and serialization below.
    let mut port = unsafe { fixture::Shader::from_raw(pectin_test_clone(raw, &mut port_root)) };
    reference::run(&mut Shader(reference_root), |limit| {
        // SAFETY: The reference owns the copied options, installs them only
        // between passes and restores the original pointer before returning.
        unsafe { pectin_test_limit(raw, limit.unwrap_or(0)) };
    });
    unroll::run(&mut Shader(port_root));
    let expected = original.serialize(None)?;
    let port_builder = port.builder().0;
    let actual = port.serialize(Some(c"after private array unrolling"))?;
    // SAFETY: No pass may now mutate the cloned shader's options.
    let restored = unsafe { pectin_test_v3d_options(port_builder) };
    (restored && expected == actual).then_some(expected.len())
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
