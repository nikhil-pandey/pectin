//! Run the original deferred-store scan and the production flush pass on
//! separate shaders. Earlier replacements survive an error in a later slice.
use super::{CleanupPass, Context, Job, Ops, Store};
use crate::nir_ffi;
use crate::texture::format::{self, reference::flush};
use core::ffi::CStr;

// SAFETY: The fixture creates private variant storage, retains the format
// keys and diagnostic span only until destruction and never frees the shader.
unsafe extern "C" {
    fn pectin_fixture_job(shader: Job) -> Job;
    fn pectin_fixture_job_free(job: Job);
    fn pectin_fixture_flush(
        job: Job,
        formats: &[u8; 16],
        width: u32,
        base: u32,
        pixel_bytes: u32,
        error: &mut [u8; 128],
        size: usize,
    );
    fn pectin_fixture_flush_failed(job: Job) -> bool;
}

#[derive(PartialEq)]
pub(crate) struct Status {
    pub ok: bool,
    pub failed: bool,
    pub error: String,
}

impl Status {
    fn error(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            failed: true,
            error: error.into(),
        }
    }
}

pub(crate) struct Config<'a> {
    pub key: u8,
    pub physical: u32,
    pub width: u32,
    pub named: &'a [u32; 17],
}

impl Config<'_> {
    /// # Safety
    /// Supply an exclusively owned shader with only the synthetic five-source
    /// imageblock stores. Native instructions must not escape this call.
    pub(crate) unsafe fn lower(&self, shader: Job, actual: bool) -> Status {
        let mut keys = [0; 16];
        keys[3] = self.key;
        let mut error = [0; 128];
        // SAFETY: Both arrays and the shader stay at fixed addresses until
        // after the last pass and the job owns all remaining context data.
        unsafe {
            let job = pectin_fixture_job(shader);
            pectin_fixture_flush(job, &keys, self.width, 64, 24, &mut error, 128);
            let status = if actual {
                let ok =
                    Ops::fixture().flush(job, self.physical, |pass| Ops::cleanup(shader, pass));
                Status {
                    ok,
                    failed: pectin_fixture_flush_failed(job),
                    error: CStr::from_bytes_until_nul(&error)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                }
            } else {
                self.reference(job, shader, &keys)
            };
            pectin_fixture_job_free(job);
            status
        }
    }

    unsafe fn reference(&self, job: Job, shader: Job, keys: &[u8; 16]) -> Status {
        use CleanupPass::*;
        // SAFETY: The fixture retains this private clone and the real variant
        // context. Complete folding before retaining any instruction handles.
        let (context, entry, stores) = unsafe {
            Ops::cleanup(shader, ConstantFolding);
            Ops::cleanup(shader, Algebraic);
            let entry = nir_ffi::pectin_sample_inline_shader_get_entrypoint(shader);
            (&*job.cast::<Context<'_>>(), entry, Store::collect(entry))
        };
        if !stores.is_empty() {
            for store in stores {
                // SAFETY: Removing earlier stores does not invalidate the
                // remaining distinct handles. The slot is a scalar constant.
                let slot = unsafe { store.slot() };
                let Some(format) = keys.get(slot as usize).and_then(|&k| format::from_key(k))
                else {
                    return Status::error(format!(
                        "texture {slot} (write): no texture bound or unsupported pixel format"
                    ));
                };
                // SAFETY: The original operands remain linked while the
                // reference emits its own pixel loop into the private shader.
                let valid = unsafe {
                    let mut builder = nir_ffi::pectin_sample_inline_builder_create(entry);
                    let input = store.input(&mut builder, context, self.physical);
                    flush::emit(&input.bind(&context.lower, slot, format), self.named)
                };
                if !valid {
                    return Status::error("imageblock flush: unsupported slice format");
                }
                // SAFETY: The replacement completed. No operand borrow survived.
                unsafe { store.remove() };
            }
            // SAFETY: All captured handles have expired. Publish changes and
            // run the original post-lowering passes in order.
            unsafe {
                nir_ffi::nir_progress(true, entry, 0);
                Ops::cleanup(shader, LowerVarsToSsa);
                Ops::cleanup(shader, DeadCode);
                Ops::cleanup(shader, RemoveDeadVariables);
            }
        }
        Status {
            ok: true,
            failed: false,
            error: String::new(),
        }
    }
}

/// # Safety
/// Supply one exclusive, validated compute clone and its initial shared
/// size. No shader handles may escape the final dead-code cleanup.
pub(crate) unsafe fn hoist(shader: Job, actual: bool, shared: u32, local: &[u32; 3]) {
    use super::{Ctx, PhantomData, hoist};

    let ops = Ops::fixture();
    // SAFETY: The job borrows the shader for a single pass. The private
    // context and both native tables are the ones used by Ops::hoist.
    unsafe {
        let job = pectin_fixture_job(shader);
        if actual {
            ops.hoist(job, local, shared, |pass| Ops::cleanup(shader, pass));
        } else {
            let ctx = Ctx((ops.context)(job, true), PhantomData);
            let workgroup = &*ops.workgroup.cast::<super::super::Ops<'_>>();
            let extra = &*ops.hoisting.cast::<hoist::HoistOps<'_>>();
            let updated = hoist::reference::run(workgroup, extra, ctx, *local, shared);
            (ops.finish_hoist)(job, updated);
            Ops::cleanup(shader, CleanupPass::DeadCode);
        }
        pectin_fixture_job_free(job);
    }
}
