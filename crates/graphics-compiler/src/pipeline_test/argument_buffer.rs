//! Address-following shaders and reflected resources from test_argument_buffer.c
//! at 74b0318d. Observe the actual offline jobs and deferred translation.

use super::{
    Descriptor, Fixture, Pass, diagnostic, mfcs_dispatch, mfcs_pipeline_create,
    mfcs_pipeline_destroy, mfrp_pass_begin, mfrp_pass_end, mfrp_pipeline_create,
    mfrp_pipeline_destroy, nir,
};
use crate::compiler_ffi::{Argument, Bindings};
use crate::pass_ffi::{Buffer, FixtureInput, fixture_draw};
use crate::render::stage::VariantKey;
use crate::schedule::Translation;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use pectin_graphics_air::compiler::{Info, check_argument_buffer};
use pectin_graphics_v3d::compiler::submitted_buffers;

const MAX_JOB_BOS: usize = 64;
type Ptr = *mut c_void;

// SAFETY: The private native adapter retains both stages and lends the
// pipeline's pthread state until destruction. rp_get_variant owns the
// stack-resident Mesa compiler job. mfcs.h describes the resource query.
unsafe extern "C" {
    fn mfrp_pipeline_arg_resource(pipeline: Ptr, stage: c_int, i: u32, out: &mut Argument)
    -> c_int;
    fn rp_get_variant(pipeline: Ptr, key: &VariantKey, error: *mut u8, capacity: usize) -> Ptr;
    fn pectin_fixture_stages(
        pipeline: Ptr,
        vs: &mut *const Info,
        fs: &mut *const Info,
        textures: &mut u32,
        samplers: &mut u32,
    );
    fn pectin_fixture_translation(
        pipeline: Ptr,
        lock: &mut Ptr,
        cond: &mut Ptr,
        state: &mut *const c_int,
        error: &mut *const c_char,
    );
    fn pthread_mutex_lock(lock: Ptr) -> c_int;
    fn pthread_cond_wait(cond: Ptr, lock: Ptr) -> c_int;
    fn pthread_mutex_unlock(lock: Ptr) -> c_int;
}

/// # Safety
/// Retain the synchronously translated pipeline through the snapshot.
unsafe fn stages(pipeline: Ptr) -> (bool, bool, u32, u32) {
    let (mut vs, mut fs) = (ptr::null(), ptr::null());
    let (mut textures, mut samplers) = (0, 0);
    // SAFETY: Both Info records have been published and are immutable.
    unsafe {
        pectin_fixture_stages(pipeline, &mut vs, &mut fs, &mut textures, &mut samplers);
        (
            (*vs).reads_addresses(),
            (*fs).reads_addresses(),
            textures,
            samplers,
        )
    }
}

/// # Safety
/// Keep a live deferred pipeline and its condition variable until unlock.
unsafe fn rejects_addresses(pipeline: Ptr) -> bool {
    let (mut lock, mut cond) = (ptr::null_mut(), ptr::null_mut());
    let (mut state, mut error) = (ptr::null(), ptr::null());
    // SAFETY: Use the pipeline's own mutex for every state and error read.
    // The condition wait returns with the same mutex held.
    unsafe {
        pectin_fixture_translation(pipeline, &mut lock, &mut cond, &mut state, &mut error);
        pthread_mutex_lock(lock);
        let result = loop {
            let current = state.read();
            if current == Translation::Done as c_int || current == Translation::Failed as c_int {
                break current;
            }
            pthread_cond_wait(cond, lock);
        };
        let message = CStr::from_ptr(error).to_string_lossy();
        let rejected = result == Translation::Failed as c_int
            && message.contains("addresses in an argument buffer");
        if !rejected {
            println!(
                "FAIL line {}: the compositor accepts a shader that follows addresses: {message}",
                line!()
            );
        }
        pthread_mutex_unlock(lock);
        rejected
    }
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let mut failures = 0;
    macro_rules! check {
        ($ok:expr, $($message:tt)*) => {
            if !$ok {
                failures += 1;
                println!("FAIL line {}: {}", line!(), format_args!($($message)*));
            }
        };
    }

    let args = fixture.buffer(4096, c"arguments");
    let used: [Buffer; MAX_JOB_BOS + 1] =
        core::array::from_fn(|_| Buffer::binding(fixture.buffer(4096, c"data")));
    let mut error = [0; 512];
    // SAFETY: The fixture owns the module. The entry name is static and
    // this kernel supplies no constants.
    let kernel = NonNull::new(unsafe {
        mfcs_pipeline_create(
            fixture.bitcode.as_ptr(),
            fixture.bitcode.len(),
            c"pointer_kernel".as_ptr(),
            ptr::null(),
            error.as_mut_ptr(),
            error.len(),
        )
    });
    check!(kernel.is_some(), "{}", diagnostic(&error));
    if let Some(kernel) = kernel {
        // SAFETY: The kernel owns its template until destruction below.
        let writes = unsafe { nir::global_writes(kernel) };
        check!(
            writes == (1, 1),
            "the kernel does not write through its addresses"
        );
        let mut bindings = Bindings::output(args.0, args.1, args.2);
        bindings.set_used(&used[..2]);
        // SAFETY: Each dispatch borrows initialized buffers and keeps the
        // same arguments and grid. Only the number of named buffers changes.
        let dispatch = |bindings: &Bindings, error: &mut [u8]| unsafe {
            mfcs_dispatch(
                kernel.as_ptr(),
                bindings,
                &[4, 1, 1],
                &[16, 1, 1],
                ptr::null(),
                error.as_mut_ptr(),
                error.len(),
            ) != 0
        };
        check!(dispatch(&bindings, &mut error), "{}", diagnostic(&error));
        // SAFETY: The synchronous dispatch has stopped writing the CSD log.
        if let Some((handles, mask)) = unsafe { submitted_buffers(fixture.backend, true) } {
            for (i, buffer) in used[..2].iter().enumerate() {
                let position = handles.iter().position(|&handle| handle == buffer.handle);
                check!(
                    position.is_some_and(|at| mask & (1_u64 << at) == 0),
                    "written buffer {i} is not synchronised"
                );
            }
        }
        bindings.set_used(&used);
        check!(
            !dispatch(&bindings, &mut error),
            "a dispatch with too many buffers ran"
        );
        // SAFETY: No further dispatch uses this kernel.
        unsafe { mfcs_pipeline_destroy(kernel.as_ptr()) };
    }

    let mut desc = Descriptor::target_fixture(
        &fixture.bitcode,
        c"pointer_vertex",
        c"plain_fragment",
        70,
        None,
    );
    // SAFETY: Descriptors borrow the same live module and static names.
    // The deferred case retains its own copy until translation finishes.
    let create = |desc: &Descriptor, error: &mut [u8]| unsafe {
        mfrp_pipeline_create(desc, error.as_mut_ptr(), error.len())
    };
    let pipeline = create(&desc, &mut error);
    // SAFETY: A successful synchronous creation publishes both Info records.
    let addresses =
        !pipeline.is_null() && matches!(unsafe { stages(pipeline) }, (true, false, _, _));
    check!(addresses, "render pipeline: {}", diagnostic(&error));
    if !pipeline.is_null() {
        let (handle, va, _) = fixture.buffer(64 * 64 * 4, c"target");
        let pass_desc = Pass::color_fixture(handle, va, 70, 64, 256, 0);
        // SAFETY: The offline target stays live through this pass.
        let pass = unsafe { mfrp_pass_begin(&pass_desc, error.as_mut_ptr(), error.len()) };
        check!(!pass.is_null(), "{}", diagnostic(&error));
        // SAFETY: Only a live pass receives a draw. The used list borrows
        // the same two initialized data buffers as the compute dispatch.
        let drawn = !pass.is_null()
            && unsafe {
                fixture_draw(
                    pass,
                    pipeline,
                    FixtureInput::Arguments(Buffer::binding(args), &used[..2]),
                    [0., 0., 64., 64., 0., 1.],
                    &mut error,
                )
            };
        check!(drawn, "draw: {}", diagnostic(&error));
        let mut us = 0;
        // SAFETY: End each successful begin once, even on draw failure.
        let ended = !pass.is_null()
            && unsafe { mfrp_pass_end(pass, &mut us, error.as_mut_ptr(), error.len()) != 0 };
        check!(ended, "pass: {}", diagnostic(&error));
        // SAFETY: The offline job has finished writing the render log.
        if let Some((handles, _)) = unsafe { submitted_buffers(fixture.backend, false) } {
            for (i, buffer) in used[..2].iter().enumerate() {
                check!(
                    handles.contains(&buffer.handle),
                    "the draw's job lacks buffer {i}"
                );
            }
        }
        // SAFETY: The render pass no longer borrows this pipeline.
        unsafe { mfrp_pipeline_destroy(pipeline) };
    }

    desc.defer_translation = 1;
    let pipeline = create(&desc, &mut error);
    check!(
        !pipeline.is_null(),
        "deferred pipeline: {}",
        diagnostic(&error)
    );
    if !pipeline.is_null() {
        // SAFETY: Keep the creator's reference until the condition wait ends.
        unsafe {
            failures += u32::from(!rejects_addresses(pipeline));
            mfrp_pipeline_destroy(pipeline);
        }
    }

    desc.defer_translation = 0;
    desc.fs_name = c"texture_fragment".as_ptr();
    let pipeline = create(&desc, &mut error);
    check!(!pipeline.is_null(), "textures: {}", diagnostic(&error));
    if !pipeline.is_null() {
        let expected = [(24, 2, 0, 1), (32, 2, 1, 0), (48, 2, 2, 0)];
        let mut r = Argument::default();
        // SAFETY: Each query borrows the published pipeline and initialized
        // disjoint output. Failed queries leave that output unchanged.
        let lookup = |stage, index, out: &mut Argument| unsafe {
            mfrp_pipeline_arg_resource(pipeline, stage, index, out) != 0
        };
        for (i, want) in expected.iter().enumerate() {
            check!(
                lookup(1, i as u32, &mut r) && (r.offset, r.buffer, r.slot, r.sampler) == *want,
                "resource {i}: offset {}, slot {}",
                r.offset,
                r.slot
            );
        }
        check!(
            !lookup(1, expected.len() as u32, &mut r) && !lookup(0, 0, &mut r),
            "more resources than the function reads"
        );
        // SAFETY: Both translated stages have been published.
        let (_, _, textures, samplers) = unsafe { stages(pipeline) };
        check!(
            textures == 7 && samplers == 1,
            "textures 0x{textures:x}, samplers 0x{samplers:x}"
        );
        // SAFETY: Every key field is integral and zero is the unspecialized
        // variant. Native compilation completes before destroying the owner.
        let selected = unsafe {
            let key: VariantKey = core::mem::zeroed();
            let variant = rp_get_variant(pipeline, &key, error.as_mut_ptr(), error.len());
            mfrp_pipeline_destroy(pipeline);
            !variant.is_null()
        };
        check!(selected, "textures: {}", diagnostic(&error));
    }

    desc.fs_name = c"indexed_fragment".as_ptr();
    let pipeline = create(&desc, &mut error);
    check!(
        pipeline.is_null() && diagnostic(&error).contains("not at a fixed place"),
        "a texture chosen by the draw: {}",
        diagnostic(&error)
    );
    failures += u32::from(!check_argument_buffer(&fixture.bitcode, &mut error));
    if failures == 0 {
        println!("PASS buffer addresses, textures and samplers in argument buffers");
    }
    failures == 0
}
