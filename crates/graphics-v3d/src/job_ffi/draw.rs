//! Borrow compiler-owned shader metadata and CPU-owned command mappings for
//! the lifetime of one mfv3d.h draw or buffer-count query.

use super::pack::commands;
use crate::abi::{Buffer, MAX_JOB_BOS};
use crate::job::draw::{
    Buffers, Draw, DrawInfo, Encoder, Error, Inputs, MAX_TEXTURES, Program, Resource, Texture,
};
use crate::job::render::Job;
use crate::shader::{RenderPipeline, Shader};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{offset_of, size_of};
use core::slice;

#[repr(C)]
struct DrawProgram {
    kinds: *const u32,
    data: *const u32,
    count: u32,
    threads: u8,
    single_seg: bool,
}

const _: () = {
    assert!(size_of::<DrawProgram>() == 24);
    assert!(offset_of!(DrawProgram, count) == 16 && offset_of!(DrawProgram, threads) == 20);
};

// SAFETY: mfv3d_job_abi.c reads Mesa 26.3.2's opaque program and device
// records. The returned uniform arrays remain owned by the shader.
unsafe extern "C" {
    fn pectin_v3d_draw_program(prog: *const c_void) -> DrawProgram;
    fn pectin_v3d_draw_info(info: *const c_void, pipeline: *const RenderPipeline) -> DrawInfo;
    fn pectin_v3d_stderr() -> *mut c_void;
    fn fprintf(stream: *mut c_void, format: *const c_char, ...) -> c_int;
}

impl Error {
    fn report(self) {
        // SAFETY: stdio owns stderr and the only conversions in these
        // static format strings take unsigned int arguments.
        unsafe {
            let file = pectin_v3d_stderr();
            match self {
                Self::Invalid => return,
                Self::MissingSsbo(slot) => fprintf(
                    file,
                    c"mfv3d: shader writes unbound buffer %u\n".as_ptr(),
                    slot,
                ),
                Self::MissingUbo(slot) => fprintf(
                    file,
                    c"mfv3d: shader reads unbound constant buffer %u\n".as_ptr(),
                    slot,
                ),
                Self::Unsupported(kind, data) => fprintf(
                    file,
                    c"mfv3d: unsupported uniform type %u (data 0x%x)\n".as_ptr(),
                    kind,
                    data,
                ),
            };
        }
    }
}

/// # Safety
/// Nonempty arrays must be aligned, immutable and initialized for 'a.
/// All uses are LP64 arrays of count 32-bit values or native pointers.
unsafe fn array<'a, T>(ptr: *const T, count: u32) -> Result<&'a [T], Error> {
    if count == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(Error::Invalid);
    }
    // SAFETY: All callers supply the retained array length from the owner.
    Ok(unsafe { slice::from_raw_parts(ptr, count as usize) })
}

/// # Safety
/// Any non-null BO must have stable handle, VA and size for these reads.
/// No other metadata or CPU mapping is accessed.
unsafe fn resource(bo: *mut Buffer, offset: u32) -> Resource {
    if bo.is_null() {
        return Resource {
            address: offset,
            ..Resource::default()
        };
    }
    // SAFETY: The caller retains this initialized buffer descriptor.
    unsafe {
        Resource {
            bo,
            handle: (*bo).handle,
            address: (*bo).offset.wrapping_add(offset),
            size: (*bo).size,
        }
    }
}

/// # Safety
/// Retain the code BO and all non-null program data, including both uniform
/// arrays, for the lifetime of the shader borrow.
unsafe fn program(shader: &Shader) -> Result<Program<'_>, Error> {
    // SAFETY: A missing code buffer is represented by a null pointer.
    let code = unsafe { resource(shader.bo, shader.code_offset) };
    if shader.prog_data.is_null() {
        // The buffer-count query also accepts uncompiled stages.
        return Ok(Program {
            code,
            ..Program::default()
        });
    }
    // SAFETY: All render stages embed an initialized v3d_prog_data prefix.
    let data = unsafe { pectin_v3d_draw_program(shader.prog_data) };
    // SAFETY: The retained program owns both immutable arrays of count words.
    let (kinds, words) = unsafe {
        (
            array(data.kinds, data.count)?,
            array(data.data, data.count)?,
        )
    };
    Ok(Program {
        code,
        kinds,
        data: words,
        threads: data.threads,
        single_seg: data.single_seg,
    })
}

/// # Safety
/// Supply a complete, immutable draw and pipeline. Retain active program
/// data and BO metadata for the callback, along with num_textures surface
/// descriptors and the used and general UBO arrays. A count query need
/// not supply offsets. No borrowed descriptor may alias the writable job.
unsafe fn with_inputs<T>(
    d: &Draw,
    p: &RenderPipeline,
    counting: bool,
    run: impl FnOnce(&Inputs<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    if p.num_vattrs as usize > p.vattr_components.len() || d.num_textures as usize > MAX_TEXTURES {
        return Err(Error::Invalid);
    }
    // SAFETY: The caller retains the initialized prefixes of both arrays.
    let used = unsafe { array(d.used, d.used_count)? };
    let (ubos, offsets) = if d.ubo_count == 0 {
        (&d.ubo_bo[..], &d.ubo_offset[..])
    } else {
        // SAFETY: General passes supply ubo_count pointers, with matching
        // byte offsets for the actual encoding operation.
        let ubos = unsafe { array(d.ubos, d.ubo_count)? };
        let offsets = if counting {
            &[][..]
        } else {
            // SAFETY: The caller supplies a parallel array while encoding.
            unsafe { array(d.ubo_offsets, d.ubo_count)? }
        };
        (ubos, offsets)
    };
    let ubo = |i| {
        let Some(&bo) = ubos.get(i) else {
            return Resource::default();
        };
        // SAFETY: The checked slot contains a retained buffer or null.
        unsafe { resource(bo, offsets.get(i).copied().unwrap_or_default()) }
    };
    let used = |i| {
        // SAFETY: Entries are borrowed from the checked used array.
        unsafe { resource(used[i], 0) }
    };
    let mut textures = [Texture::default(); MAX_TEXTURES];
    let textures = &mut textures[..d.num_textures as usize];
    for (out, binding) in textures.iter_mut().zip(&d.textures) {
        // SAFETY: Active non-null surfaces are immutable during encoding.
        if let Some(&surface) = unsafe { binding.surface.as_ref() } {
            *out = Texture {
                surface,
                // SAFETY: The owner retains the backing BO through completion.
                buffer: unsafe { resource(surface.bo, 0) },
            };
        }
    }
    let mut vertex = [Resource::default(); 5];
    // SAFETY: The primary slot contains a retained BO or null.
    vertex[0] = unsafe { resource(d.vb.bo, 0) };
    for i in 0..p.num_vattrs as usize {
        let slot = d.slot(i);
        if slot != 0 {
            // SAFETY: slot() maps the four retained extra slots to 1..=4.
            vertex[slot] = unsafe { resource(d.extra_vbs[slot - 1].bo, 0) };
        }
    }
    // SAFETY: The draw retains these three stages and their programs.
    let (cs, vs, fs) = unsafe { (program(&p.cs)?, program(&p.vs)?, program(&p.fs)?) };
    let (gs_bin, gs) = if p.has_gs {
        // SAFETY: Only layered pipelines own a geometry shader pair.
        unsafe { (program(&p.gs_bin)?, program(&p.gs)?) }
    } else {
        (Program::default(), Program::default())
    };
    // SAFETY: All optional buffer descriptors are retained by the caller.
    let (spill, index, counter) = unsafe {
        (
            resource(p.spill_bo, 0),
            resource(d.index_bo, 0),
            resource(d.counter_bo, 0),
        )
    };
    run(&Inputs {
        draw: d,
        pipeline: p,
        cs,
        vs,
        fs,
        gs_bin,
        gs,
        vertex,
        textures,
        spill,
        index,
        counter,
        ubo: &ubo,
        used: &used,
    })
}

/// # Safety
/// All entries in the job's registered prefix must be retained BOs.
unsafe fn buffers(job: &Job) -> Result<Buffers, Error> {
    let count = job.bo_count as usize;
    let mut entries = [Resource::default(); MAX_JOB_BOS];
    for (out, &bo) in entries
        .iter_mut()
        .zip(job.bos.get(..count).ok_or(Error::Invalid)?)
    {
        // SAFETY: Only the initialized prefix is visited.
        *out = unsafe { resource(bo, 0) };
    }
    Ok(Buffers {
        entries,
        count,
        failed: job.failed,
    })
}

/// # Safety
/// Lend a live initialized job, draw and pipeline read-only. Retain the
/// job's BOs and the active inputs required by with_inputs for this call.
// SAFETY: Unique mfv3d.h buffer preflight entry point.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_draw_new_bos(raw: *const Job, draw: *const Draw) -> u32 {
    // SAFETY: The job, draw and pipeline are immutable during preflight.
    unsafe { new_bos(&*raw, &*draw) }
}

/// # Safety
/// Retain the active draw bindings, compiled pipeline and job buffers
/// immutably through this preflight.
unsafe fn new_bos(job: &Job, draw: &Draw) -> u32 {
    // SAFETY: The caller retains the initialized pipeline.
    let pipeline = unsafe { &*draw.pipeline };
    // SAFETY: The caller retains the initialized BO prefix and all active
    // bindings. No command storage is accessed during preflight.
    unsafe {
        with_inputs(draw, pipeline, true, |input| {
            Ok(input.new_buffers(&buffers(job)?))
        })
    }
    .unwrap_or_default()
}

/// Return the job's current buffer count and this draw's additional buffers.
///
/// # Safety
/// Supply an initialized mf_job and mf_draw. Keep their active BOs and
/// pipeline live and immutable for this preflight.
#[cfg(not(test))]
pub unsafe fn draw_buffer_counts(job: *const c_void, draw: *const c_void) -> (u32, u32) {
    // SAFETY: These are the caller's stable job and active draw bindings.
    unsafe {
        let job = &*job.cast::<Job>();
        (job.bo_count, new_bos(job, &*draw.cast::<Draw>()))
    }
}

/// Encode one compiler draw and return its position in this job.
///
/// # Safety
/// Supply a stationary exclusive mf_job with disjoint CPU-owned command
/// mappings and a separate initialized mf_draw. Retain all active inputs,
/// buffers and shaders through GPU completion.
#[cfg(not(test))]
pub unsafe fn encode_compiler_draw(job: *mut c_void, draw: *const c_void) -> Option<u32> {
    // SAFETY: Job ownership covers both encoding and reading its new count.
    unsafe {
        let job = &mut *job.cast::<Job>();
        encode(job, &*draw.cast::<Draw>()).then_some(job.draw_count)
    }
}

/// # Safety
/// Exclusively lend a stationary, initialized job with disjoint, CPU-owned BCL and
/// indirect mappings until this call returns. No GPU work may still be
/// accessing them. The job retains a live device. The caller retains all
/// active draw inputs as in with_inputs, the optional nrt blend states,
/// and each referenced BO until GPU completion. Synchronize before submit.
// SAFETY: Unique mfv3d.h draw entry point. The encoder never submits work.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_draw(raw: *mut Job, draw: *const Draw) -> bool {
    // SAFETY: The native caller supplies a complete immutable draw.
    unsafe { encode(&mut *raw, &*draw) }
}

/// # Safety
/// Own a stationary initialized job and disjoint writable command lists.
/// Lend the complete draw, retaining all BOs and shaders through completion.
pub(crate) unsafe fn encode(job: &mut Job, draw: &Draw) -> bool {
    // SAFETY: The draw retains its compiled pipeline.
    let p = unsafe { &*draw.pipeline };
    if !draw.compatible(p, job) {
        job.failed = true;
        return false;
    }
    if job.nrt as usize > job.rt.len()
        || job.indirect.bo.is_null()
        || p.cs.prog_data.is_null()
        || p.vs.prog_data.is_null()
        || p.fs.prog_data.is_null()
        || (p.has_gs && (p.gs_bin.prog_data.is_null() || p.gs.prog_data.is_null()))
    {
        return false;
    }
    let targets = if draw.rt.is_null() {
        None
    } else {
        // SAFETY: A non-null rt array has one entry per checked render target.
        unsafe { array(draw.rt, job.nrt) }.ok()
    };
    // SAFETY: Mesa owns each program and the live device record. Read only
    // the fields belonging to active stages and immutable device state.
    let (info, draw_index, indirect_base) = unsafe {
        (
            pectin_v3d_draw_info((*job.dev).devinfo, p),
            (*job.dev).has_draw_index_record,
            (*job.indirect.bo).offset,
        )
    };
    // SAFETY: The job retains all previously registered descriptors.
    let Ok(mut buffers) = (unsafe { buffers(job) }) else {
        return false;
    };
    let (binning, state) = (job.bcl, job.indirect);
    // SAFETY: The two disjoint mappings belong to the caller until submission.
    // Local descriptors hold the initial cursors while the job bounds change.
    let (Some(mut bcl), Some(mut indirect)) = (unsafe { (commands(&binning), commands(&state)) })
    else {
        job.failed = true;
        return false;
    };
    let encode = |input: &Inputs<'_>| {
        Encoder {
            inputs: input,
            info: &info,
            targets,
            indirect_base,
            draw_index,
            layers: job.layers,
        }
        .encode(job, &mut buffers, &mut indirect, &mut bcl)
    };
    // SAFETY: Bindings and shader metadata stay live for the encoder's call.
    let result = unsafe { with_inputs(draw, p, false, encode) };
    // Preserve partial writes and residency on rejection or capacity failure.
    for i in job.bo_count as usize..buffers.count {
        job.bos[i] = buffers.entries[i].bo;
    }
    job.bo_count = buffers.count as u32;
    job.bcl.next = binning.base.wrapping_add(bcl.offset);
    job.indirect.next = state.base.wrapping_add(indirect.offset);
    job.failed |= buffers.failed || bcl.failed || indirect.failed;
    if let Err(error) = result {
        error.report();
        return false;
    }
    !job.failed
}
