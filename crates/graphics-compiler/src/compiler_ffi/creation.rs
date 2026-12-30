//! Native allocation and publication for a compute template. AIR and the
//! resource analysis run directly on its unpublished storage.
use super::{fopen, free, getenv, snprintf};
use crate::compiler::Usage;
use crate::compiler::pipeline::{self, Create};
use crate::render::Constants;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use pectin_graphics_air::compiler::{Stage, Varyings};
use pectin_graphics_v3d::compiler::{now_ns, record_setup};

// SAFETY: stdio.h. These calls use a private stream opened with fopen.
unsafe extern "C" {
    fn fwrite(data: *const c_void, size: usize, count: usize, stream: *mut c_void) -> usize;
    fn fclose(stream: *mut c_void) -> core::ffi::c_int;
}

#[repr(C)]
struct Source {
    bitcode: *const c_void,
    size: usize,
    name: *const c_char,
    inputs: Inputs,
}

#[repr(C)]
struct Inputs {
    packed: *const Constants,
    set: *const [u64; 2],
    values: *const u8,
    raw: bool,
}

/// # Safety
/// Each set bit selects a live four-byte word or sixteen-byte row.
/// No storage is needed for an empty mask.
unsafe fn pack_constants(set: [u64; 2], values: *const u8, raw: bool) -> Option<Constants> {
    let width = if raw { 16 } else { 4 };
    Constants::pack(set, |index, row| {
        // SAFETY: pack visits only selected rows in 0..128. The caller
        // supplied the row bytes and the temporary output is disjoint.
        let source =
            unsafe { core::slice::from_raw_parts(values.add(index * width).cast(), width) };
        row[..width].copy_from_slice(source);
    })
}

/// # Safety
/// Lend an initialized mask and disjoint output table. For each selected
/// bit, values must contain the corresponding initialized 16-byte raw row
/// or four-byte word. Neither input is retained after the call.
// SAFETY: Unique implementation of pectin_pack_constants in mfcs_render.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pack_constants(
    set: &[u64; 2],
    values: *const u8,
    raw: bool,
    out: &mut core::mem::MaybeUninit<Constants>,
) -> bool {
    // SAFETY: The fixture supplies the selected rows as for creation.
    let Some(table) = (unsafe { pack_constants(*set, values, raw) }) else {
        return false;
    };
    out.write(table);
    true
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
    stream: *const *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    begin: unsafe extern "C" fn(*mut c_void, *const Constants) -> Stage,
    end: unsafe extern "C" fn(),
    fields: unsafe extern "C" fn(*mut c_void) -> Template,
    analysis: &'static crate::coarsen_ffi::analysis::Ops,
    print: unsafe extern "C" fn(*mut c_void, *mut c_void),
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Source>() == 56 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, bitcode) == 0 && offset_of!(Source, size) == 8);
    assert!(offset_of!(Source, name) == 16 && offset_of!(Source, inputs) == 24);
    assert!(size_of::<Inputs>() == 32 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, packed) == 0 && offset_of!(Inputs, set) == 8);
    assert!(offset_of!(Inputs, values) == 16 && offset_of!(Inputs, raw) == 24);
    assert!(size_of::<Template>() == 40 && align_of::<Template>() == 8);
    assert!(offset_of!(Template, name) == 0 && offset_of!(Template, shader) == 8);
    assert!(offset_of!(Template, usage) == 16 && offset_of!(Template, stage) == 24);
    assert!(offset_of!(Template, instructions) == 28 && offset_of!(Template, buffers) == 32);
    assert!(offset_of!(Template, samplers) == 36);
    assert!(size_of::<Ops>() == 64 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, stream) == 0 && offset_of!(Ops, allocate) == 8);
    assert!(offset_of!(Ops, begin) == 16 && offset_of!(Ops, end) == 24);
    assert!(offset_of!(Ops, fields) == 32 && offset_of!(Ops, analysis) == 40);
    assert!(offset_of!(Ops, print) == 48 && offset_of!(Ops, log) == 56);
};

/// # Safety
/// Supply a live creation context and a synchronous, non-unwinding driver.
/// Supply an optional packed table or a two-word mask with selected rows
/// as required by pack_constants. A missing raw byte table is ignored.
/// Begin lends these constants only through synchronous AIR translation.
/// The error buffer has room for at least one byte even if size is zero.
/// A successful translation retains its shader until release or publication.
/// Keep the kernel name, bitcode span and stream slot live for this call.
/// Any selected log must remain open through printing and logging.
/// The begin callback acquires the compiler lock and supplies a stage meeting
/// Stage::translate's contract. End releases that same lock on either outcome.
/// The creation job and analysis callbacks must meet the requirements of
/// analysis::Ops::scan for the newly translated template.
// SAFETY: Unique implementation of pectin_cs_create in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_create(
    ready: bool,
    context: *mut c_void,
    source: &Source,
    error: *mut c_char,
    size: usize,
    ops: &Ops,
) -> *mut c_void {
    let name = source.name;
    let inputs = &source.inputs;
    let packed = if inputs.set.is_null() || (inputs.raw && inputs.values.is_null()) {
        None
    } else {
        // SAFETY: The caller supplies both mask words and all selected values.
        unsafe { pack_constants(*inputs.set, inputs.values, inputs.raw) }
    };
    let constants = packed.as_ref().map_or(inputs.packed, core::ptr::from_ref);
    // SAFETY: The caller provides a writable first byte on every path.
    unsafe { error.write(0) };
    let mut pipeline = core::ptr::null_mut();
    let mut fields = Template::default();
    let ok = pipeline::create(ready, |step| {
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
                        // SAFETY: snprintf terminates the bounded path. Open
                        // exclusively and close our private stream after the
                        // original bitcode span has been consumed.
                        unsafe {
                            snprintf(
                                path.as_mut_ptr(),
                                path.len(),
                                c"%s/%03d-%s.bc".as_ptr(),
                                dir,
                                serial,
                                name,
                            );
                            let stream = fopen(path.as_ptr(), c"wx".as_ptr());
                            if !stream.is_null() {
                                fwrite(source.bitcode, 1, source.size, stream);
                                fclose(stream);
                            }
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
                let stage = unsafe { (ops.begin)(context, constants) };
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
                // SAFETY: The log slot and shader stay live. Mesa consumes
                // both synchronously and the environment value is not retained.
                unsafe {
                    let stream = *ops.stream;
                    if !stream.is_null() && !getenv(c"MFCS_LOG_NIR".as_ptr()).is_null() {
                        (ops.print)(fields.shader, stream);
                    }
                }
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
    });
    if ok { pipeline } else { core::ptr::null_mut() }
}
