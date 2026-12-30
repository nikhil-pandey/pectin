//! Native allocation and publication for a compute template. AIR and the
//! resource analysis run directly on its unpublished storage.
use super::{free, snprintf};
use crate::compiler::Usage;
use crate::compiler::pipeline::{self, Create};
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use pectin_graphics_air::compiler::{Stage, Varyings};
use pectin_graphics_v3d::compiler::{now_ns, record_setup};

// SAFETY: stdlib.h. Only read the returned string during dump preparation.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
}

#[derive(Default)]
#[repr(C)]
struct Template {
    name: *mut c_char,
    shader: *mut c_void,
    usage: *const Usage,
    stage: u32,
    instructions: u32,
    buffers: u32,
    samplers: u32,
}

#[repr(C)]
struct Ops {
    dump: unsafe extern "C" fn(*mut c_void, *const c_char),
    allocate: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    begin: unsafe extern "C" fn(*mut c_void) -> Stage,
    end: unsafe extern "C" fn(),
    fields: unsafe extern "C" fn(*mut c_void) -> Template,
    analysis: &'static crate::coarsen_ffi::analysis::Ops,
    print: unsafe extern "C" fn(*mut c_void),
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Template>() == 40 && align_of::<Template>() == 8);
    assert!(offset_of!(Template, name) == 0 && offset_of!(Template, shader) == 8);
    assert!(offset_of!(Template, usage) == 16 && offset_of!(Template, stage) == 24);
    assert!(offset_of!(Template, instructions) == 28 && offset_of!(Template, buffers) == 32);
    assert!(offset_of!(Template, samplers) == 36);
    assert!(size_of::<Ops>() == 64 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, dump) == 0 && offset_of!(Ops, allocate) == 8);
    assert!(offset_of!(Ops, begin) == 16 && offset_of!(Ops, end) == 24);
    assert!(offset_of!(Ops, fields) == 32 && offset_of!(Ops, analysis) == 40);
    assert!(offset_of!(Ops, print) == 48 && offset_of!(Ops, log) == 56);
};

/// # Safety
/// Supply a live creation context and a synchronous, non-unwinding driver.
/// A successful translation retains its shader until release or publication.
/// The kernel name is a live C string. Dump borrows a terminated path only
/// for this call and writes the original kernel bytes from the creation job.
/// The begin callback acquires the compiler lock and supplies a stage meeting
/// Stage::translate's contract. End releases that same lock on either outcome.
/// The creation job and analysis callbacks must meet the requirements of
/// analysis::Ops::scan for the newly translated template.
// SAFETY: Unique implementation of pectin_cs_create in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_create(
    ready: bool,
    context: *mut c_void,
    name: *const c_char,
    error: *mut c_char,
    size: usize,
    ops: &Ops,
) -> bool {
    let mut pipeline = core::ptr::null_mut();
    let mut fields = Template::default();
    pipeline::create(ready, |step| {
        match step {
            Create::NoBackend => {
                // SAFETY: The native creator lends its diagnostic span even on early failure.
                unsafe { snprintf(error, size, c"mfcs: GPU back end not initialised".as_ptr()) };
            }
            Create::Dump => {
                // SAFETY: Consume the environment pointer immediately. The
                // creation job keeps the kernel name alive throughout.
                let dir = unsafe { getenv(c"MFCS_DUMP".as_ptr()) };
                if !dir.is_null() {
                    // SAFETY: The requested dump has a terminated kernel name.
                    let kernel = unsafe { CStr::from_ptr(name) };
                    if let Some(serial) = pipeline::dump_serial(kernel.to_bytes()) {
                        let mut path = [0; 512];
                        // SAFETY: Preserve snprintf's bounded path truncation.
                        // The native writer retains no pointer to this buffer.
                        unsafe {
                            snprintf(
                                path.as_mut_ptr(),
                                path.len(),
                                c"%s/%03d-%s.bc".as_ptr(),
                                dir,
                                serial,
                                name,
                            );
                            (ops.dump)(context, path.as_ptr());
                        }
                    }
                }
            }
            Create::Allocate => {
                // SAFETY: A successful allocation installs a private, zeroed pipeline.
                pipeline = unsafe { (ops.allocate)(context) };
                if pipeline.is_null() {
                    // SAFETY: This failed request still owns its diagnostic span.
                    unsafe { snprintf(error, size, c"out of memory".as_ptr()) };
                    return false;
                }
            }
            Create::Translate => {
                let mut varyings = Varyings::default();
                // SAFETY: Allocate has installed a private pipeline. Acquire
                // the lock before timing translation into its exclusive fields.
                let stage = unsafe { (ops.begin)(context) };
                let start = now_ns();
                // SAFETY: The creation job retains all inputs and the local
                // varying table is independent of the new pipeline and log.
                let ok = unsafe { stage.translate(&mut varyings) };
                record_setup(now_ns().wrapping_sub(start), 0);
                // SAFETY: The matching begin acquired this lock on this thread.
                unsafe { (ops.end)() };
                return ok;
            }
            Create::IsKernel => {
                // SAFETY: AIR initialized the fields. The native adapter
                // checks MESA_SHADER_COMPUTE and the name capacity at build time.
                fields = unsafe { (ops.fields)(pipeline) };
                return fields.stage == 5;
            }
            Create::WrongStage => {
                // SAFETY: The original kernel name is disjoint from the output.
                unsafe { snprintf(error, size, c"%s is not a kernel function".as_ptr(), name) };
            }
            Create::ReleaseShader => {
                // SAFETY: The rejected shader still belongs exclusively to this call.
                unsafe { (ops.analysis.release)(fields.shader) };
            }
            Create::Free => {
                // SAFETY: Failure transfers the unpublished calloc allocation back.
                unsafe { free(pipeline) };
            }
            Create::Scan => {
                // SAFETY: The 128-byte name slot and the usage output are
                // exclusive. Keep the shader live and immutable during analysis.
                unsafe {
                    snprintf(fields.name, 128, c"%s".as_ptr(), name);
                    return ops.analysis.scan(context);
                }
            }
            Create::PrintShader => {
                // SAFETY: The native logger borrows this live shader synchronously.
                unsafe { (ops.print)(fields.shader) };
            }
            Create::Log => {
                // SAFETY: Scanning published the usage flags. The native logger
                // consumes terminated names and unsigned integer counts.
                unsafe {
                    let usage = &*fields.usage;
                    let shape = if usage.retile_ok {
                        c"re-tileable"
                    } else {
                        c"fixed threadgroup shape"
                    };
                    (ops.log)(
                        c"mfcs: pipeline %s: %u LLVM instructions, buffers 0x%x textures r 0x%x w 0x%x q 0x%x, samplers 0x%x (+%u inline), %s".as_ptr(),
                        name, fields.instructions, fields.buffers, usage.tex_read_mask, usage.tex_write_mask,
                        usage.tex_query_mask, usage.smp_mask, fields.samplers, shape.as_ptr(),
                    );
                }
            }
        }
        true
    })
}
