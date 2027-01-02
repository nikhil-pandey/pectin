//! Allocate and publish a compute template. AIR translation and the resource
//! scan operate directly on its unpublished storage.
use super::{calloc, fopen, free, getenv, metadata::Storage, snprintf, startup};
use crate::coarsen_ffi::analysis;
use crate::compiler::pipeline::{self, Create};
#[cfg(test)]
pub(crate) mod parity;

use crate::render::Constants;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_air::compiler::{Linked, Stage, Varyings};
use pectin_graphics_v3d::compiler::{now_ns, record_setup};

// SAFETY: stdio.h. These calls use a private stream opened with fopen.
unsafe extern "C" {
    fn fwrite(data: *const c_void, size: usize, count: usize, stream: *mut c_void) -> usize;
    fn fclose(stream: *mut c_void) -> core::ffi::c_int;
}

// SAFETY: Mesa's shader printer only borrows the template and log stream.
unsafe extern "C" {
    fn nir_print_shader(shader: *mut c_void, stream: *mut c_void);
}

#[derive(Default)]
pub(crate) struct Options {
    pub(crate) constants: *const Constants,
    pub(crate) set: *const [u64; 2],
    pub(crate) rows: *const u8,
    pub(crate) linked: *const Linked,
    pub(crate) count: u32,
    pub(crate) opencl: bool,
}

// The Mesa cursor contains native pointers and a partially initialized
// workgroup traversal. Both owners check its extent and alignment.
#[repr(C, align(8))]
struct Cursor([MaybeUninit<u8>; 224]);

#[repr(C)]
struct Scan {
    pipeline: *mut Storage,
    cursor: Cursor,
}

const _: () = {
    assert!(size_of::<Cursor>() == 224 && align_of::<Cursor>() == 8);
    assert!(size_of::<Scan>() == 232 && align_of::<Scan>() == 8);
    assert!(offset_of!(Scan, pipeline) == 0 && offset_of!(Scan, cursor) == 8);
};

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
/// Enter unlocked with a stable backend. Keep the NUL-terminated name,
/// bitcode, linked modules, selected constants and any log stream live.
/// Raw masks select initialized sixteen-byte rows. The error buffer must
/// have at least one writable byte even when capacity is zero. The caller
/// owns any returned pipeline and must release it after its last use.
pub(crate) unsafe fn create_pipeline(
    bitcode: *const u8,
    length: usize,
    name: *const c_char,
    options: Options,
    diagnostic: *mut u8,
    size: usize,
) -> *mut c_void {
    let state = startup::state();
    // SAFETY: Initialization has completed and no backend replacement is
    // concurrent with creation. Check readiness before any dump or allocation.
    let ready = unsafe { *state.ready };
    let packed = if options.set.is_null() || options.rows.is_null() {
        None
    } else {
        // SAFETY: Both mask words and each selected row are live.
        unsafe { pack_constants(*options.set, options.rows, true) }
    };
    let constants = packed.as_ref().map_or(options.constants, ptr::from_ref);
    let error = diagnostic.cast::<c_char>();
    // SAFETY: The caller provides a writable first byte on every path.
    unsafe { error.write(0) };
    let mut pipeline = ptr::null_mut::<Storage>();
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
                                fwrite(bitcode.cast(), 1, length, stream);
                                fclose(stream);
                            }
                        }
                    }
                }
            }
            Create::Allocate => {
                // SAFETY: A successful allocation installs a private, zeroed pipeline.
                pipeline = unsafe { calloc(1, size_of::<Storage>()) }.cast();
                if pipeline.is_null() {
                    // SAFETY: This failed request still owns its diagnostic span.
                    unsafe { snprintf(error, size, c"out of memory".as_ptr()) };
                    return false;
                }
            }
            Create::Translate => {
                let mut varyings = Varyings::default();
                // SAFETY: The lock protects the device. AIR borrows all
                // inputs, including the packed mf_air_constants layout,
                // and writes two disjoint fields of the private pipeline.
                return unsafe {
                    startup::locked(|state| {
                        let stage = Stage {
                            device: state.device,
                            bitcode,
                            size: length,
                            name,
                            constants: constants.cast(),
                            linked: options.linked,
                            count: options.count,
                            opencl: options.opencl,
                            info: &raw mut (*pipeline).metadata.info,
                            shader: &raw mut (*pipeline).metadata.template,
                            error,
                            capacity: size,
                        };
                        let start = now_ns();
                        let ok = stage.translate(&mut varyings);
                        record_setup(now_ns().wrapping_sub(start), 0);
                        ok
                    })
                };
            }
            Create::IsKernel => {
                // SAFETY: AIR initialized the record. The native adapter
                // checks the value of MESA_SHADER_COMPUTE at build time.
                return unsafe { (*pipeline).metadata.info.stage() == 5 };
            }
            Create::WrongStage => {
                // SAFETY: The original kernel name is disjoint from the output.
                unsafe { snprintf(error, size, c"%s is not a kernel function".as_ptr(), name) };
            }
            Create::ReleaseShader => {
                // SAFETY: The rejected shader still belongs exclusively to this call.
                unsafe { (analysis::operations().release)((*pipeline).metadata.template) };
            }
            Create::Free => {
                // SAFETY: Failure transfers the unpublished calloc allocation back.
                unsafe { free(pipeline.cast()) };
            }
            Create::Scan => {
                // SAFETY: The 128-byte name slot and the usage output are
                // exclusive. Keep the shader live and immutable during analysis.
                unsafe {
                    let output = &mut (*pipeline).metadata.name;
                    snprintf(
                        output.as_mut_ptr().cast(),
                        output.len(),
                        c"%s".as_ptr(),
                        name,
                    );
                    let mut scan = Scan {
                        pipeline,
                        cursor: Cursor([MaybeUninit::new(0); 224]),
                    };
                    return analysis::operations().scan(ptr::from_mut(&mut scan).cast());
                }
            }
            Create::PrintShader => {
                // SAFETY: The log slot and shader stay live. Mesa consumes
                // both synchronously and the environment value is not retained.
                unsafe {
                    let stream = *state.stream;
                    if !stream.is_null() && !getenv(c"MFCS_LOG_NIR".as_ptr()).is_null() {
                        nir_print_shader((*pipeline).metadata.template, stream);
                    }
                }
            }
            Create::Log => {
                // SAFETY: Scanning published the usage flags. The native logger
                // consumes terminated names and unsigned integer counts.
                unsafe {
                    let usage = &(*pipeline).metadata.usage;
                    let info = &(*pipeline).metadata.info;
                    let shape = if usage.retile_ok {
                        c"re-tileable"
                    } else {
                        c"fixed threadgroup shape"
                    };
                    (state.log)(
                        c"mfcs: pipeline %s: %u LLVM instructions, buffers 0x%x textures r 0x%x w 0x%x q 0x%x, samplers 0x%x (+%u inline), %s".as_ptr(),
                        name, info.instructions(), info.buffer_mask(), usage.tex_read_mask, usage.tex_write_mask,
                        usage.tex_query_mask, usage.smp_mask, info.inline_sampler_count(), shape.as_ptr(),
                    );
                }
            }
        }
        true
    });
    if ok { pipeline.cast() } else { ptr::null_mut() }
}

/// # Safety
/// Supply the module, optional packed AIR table and output required by create_pipeline.
// SAFETY: Sole Metal entry for a regular compute kernel in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_create(
    bitcode: *const u8,
    length: usize,
    name: *const c_char,
    constants: *const Constants,
    error: *mut u8,
    capacity: usize,
) -> *mut c_void {
    let options = Options {
        constants,
        ..Options::default()
    };
    // SAFETY: All inputs remain borrowed through the synchronous creation.
    unsafe { create_pipeline(bitcode, length, name, options, error, capacity) }
}

/// # Safety
/// Meet create_pipeline's requirements with count linked function records.
// SAFETY: Sole Metal linked compute entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_create_linked(
    bitcode: *const u8,
    length: usize,
    name: *const c_char,
    constants: *const Constants,
    linked: *const Linked,
    count: u32,
    error: *mut u8,
    capacity: usize,
) -> *mut c_void {
    let options = Options {
        constants,
        linked,
        count,
        ..Options::default()
    };
    // SAFETY: The caller lends the linked module list through translation.
    unsafe { create_pipeline(bitcode, length, name, options, error, capacity) }
}

/// # Safety
/// Meet create_pipeline's requirements for an OpenCL module.
// SAFETY: Sole Metal OpenCL kernel entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_create_opencl(
    bitcode: *const u8,
    length: usize,
    name: *const c_char,
    error: *mut u8,
    capacity: usize,
) -> *mut c_void {
    let options = Options {
        opencl: true,
        ..Options::default()
    };
    // SAFETY: This module requires neither constants nor linked functions.
    unsafe { create_pipeline(bitcode, length, name, options, error, capacity) }
}

/// # Safety
/// Meet create_pipeline's requirements with selected sixteen-byte constant rows.
// SAFETY: Sole Metal raw constant entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_create_raw(
    bitcode: *const u8,
    length: usize,
    name: *const c_char,
    set: *const [u64; 2],
    rows: *const u8,
    error: *mut u8,
    capacity: usize,
) -> *mut c_void {
    let options = Options {
        set,
        rows,
        ..Options::default()
    };
    // SAFETY: Any non-null pair identifies all rows selected by set.
    unsafe { create_pipeline(bitcode, length, name, options, error, capacity) }
}
