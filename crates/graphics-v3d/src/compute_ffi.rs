//! mfv3d.h compute bindings and the per-device scratch BO lifetime.

#![allow(
    unsafe_code,
    reason = "Mesa program metadata, native buffer mappings and device submission callbacks"
)]

use crate::abi::{Buffer, ComputeData, Device, MAX_JOB_BOS};
use crate::compute::{
    Binding, Error, Job, MAX_TEXTURES, Resource, STATE_BYTES, Slot, Texture, Uniforms,
};
use crate::device_ffi::{allocate_buffer, record_sync, release_buffer};
use crate::job::pack::Commands;
use crate::job::texture::TextureBinding;
use crate::shader::ComputePipeline;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

#[cfg(native_device_test)]
#[path = "device_test/compute.rs"]
pub(crate) mod tests;

#[repr(C)]
pub struct Dispatch {
    pipeline: *const ComputePipeline,
    count: [u32; 3],
    base: [u32; 3],
    ubo_bo: [*mut Buffer; 32],
    ubo_offset: [u32; 32],
    ubo_size: [u32; 32],
    ssbo_bo: [*mut Buffer; 64],
    ssbo_offset: [u32; 64],
    ssbo_size: [u32; 64],
    ssbo_readonly_mask: u64,
    textures: [TextureBinding; MAX_TEXTURES],
    num_textures: u32,
    all: [u32; 3],
    not_first: bool,
    not_last: bool,
    used: *const *mut Buffer,
    used_count: u32,
    used_written: bool,
}

const _: () = {
    assert!(size_of::<Dispatch>() == 2128 && align_of::<Dispatch>() == 8);
    assert!(offset_of!(Dispatch, count) == 8 && offset_of!(Dispatch, base) == 20);
    assert!(offset_of!(Dispatch, ubo_bo) == 32 && offset_of!(Dispatch, ssbo_bo) == 544);
    assert!(offset_of!(Dispatch, ubo_offset) == 288 && offset_of!(Dispatch, ubo_size) == 416);
    assert!(offset_of!(Dispatch, ssbo_offset) == 1056 && offset_of!(Dispatch, ssbo_size) == 1312);
    assert!(offset_of!(Dispatch, ssbo_readonly_mask) == 1568);
    assert!(offset_of!(Dispatch, textures) == 1576);
    assert!(offset_of!(Dispatch, num_textures) == 2088 && offset_of!(Dispatch, all) == 2092);
    assert!(offset_of!(Dispatch, not_first) == 2104 && offset_of!(Dispatch, used) == 2112);
    assert!(offset_of!(Dispatch, used_count) == 2120 && offset_of!(Dispatch, used_written) == 2124);
};

// The compiler owns this record until submission. Keep the checked native
// layout here with the reader instead of duplicating it in the compiler.
#[cfg(not(test))]
impl Dispatch {
    /// # Safety
    /// Supply an exclusive, aligned writable dispatch and the retained
    /// parameter BO. No active slice may still use the prior bindings.
    pub unsafe fn initialize(output: *mut Self, params: *mut Buffer, size: u32) {
        // SAFETY: Dispatch consists solely of integers, flags and pointers,
        // including all texture slots. Zero is valid for each field.
        unsafe {
            output.write_bytes(0, 1);
            (*output).ubo_bo[31] = params;
            (*output).ubo_size[31] = size;
        }
    }

    /// Select a successfully compiled program and its physical workgroup.
    ///
    /// # Safety
    /// Retain the selected compute pipeline through every slice of this box.
    pub unsafe fn select(&mut self, program: &crate::shader::ffi::ComputeStorage) -> [u32; 3] {
        self.pipeline = core::ptr::from_ref(program).cast();
        // SAFETY: The transparent storage contains a live initialized program.
        unsafe { (*self.pipeline).local_size }
    }

    pub fn bind_texture(
        &mut self,
        unit: usize,
        surface: *const crate::job::Surface,
        state: &crate::job::texture::SamplerState,
    ) {
        self.textures[unit].bind(surface, state);
    }

    /// Metal constant and device buffers share a slot in the two tables.
    pub fn bind_buffer(&mut self, index: usize, bo: *mut Buffer, offset: u32, size: u32) {
        self.ubo_bo[index] = bo;
        self.ubo_offset[index] = offset;
        self.ubo_size[index] = size;
        self.bind_storage(index, bo, offset, size);
    }

    pub fn bind_storage(&mut self, index: usize, bo: *mut Buffer, offset: u32, size: u32) {
        self.ssbo_bo[index] = bo;
        self.ssbo_offset[index] = offset;
        self.ssbo_size[index] = size;
    }

    pub fn bind_used(&mut self, buffers: *const *mut Buffer, written: bool, count: u32) {
        self.used = buffers;
        self.used_written = written;
        self.used_count = count;
    }

    pub fn publish(&mut self, read_only: u64, textures: u32, groups: [u32; 3]) {
        self.ssbo_readonly_mask = read_only;
        self.num_textures = textures;
        self.all = groups;
    }
}

// SAFETY: Signatures from Mesa 26.3.2 v3d_util.h and stdio.h.
unsafe extern "C" {
    fn v3d_csd_choose_workgroups_per_supergroup(
        info: *const crate::abi::DeviceInfo,
        can_use_supergroups: bool,
        barrier: bool,
        threads: u32,
        groups: u32,
        size: u32,
    ) -> u32;
    fn fprintf(file: *mut c_void, format: *const c_char, ...) -> c_int;
}

impl Error {
    fn report(self) {
        // SAFETY: stdio owns stderr. All formats are static C strings and
        // their only conversion specifiers take C unsigned int arguments.
        unsafe {
            let file = crate::device_ffi::STDERR;
            match self {
                Self::Invalid => return,
                Self::UniformAllocation(size) => fprintf(file, c"mfv3d csd: no uniform buffer (%u bytes)\n".as_ptr(), size),
                Self::SharedAllocation(size, count) => fprintf(file, c"mfv3d csd: no threadgroup memory buffer (%u bytes x %u workgroups)\n".as_ptr(), size, count),
                Self::UniformSize(count, size) => fprintf(file, c"mfv3d csd: %u uniforms do not fit %u bytes\n".as_ptr(), count, size),
                Self::MissingUbo(index) => fprintf(file, c"mfv3d csd: unbound UBO %u\n".as_ptr(), index),
                Self::MissingUboSize(index) => fprintf(file, c"mfv3d csd: size of unbound UBO %u\n".as_ptr(), index),
                Self::MissingSsbo(index) => fprintf(file, c"mfv3d csd: unbound SSBO %u\n".as_ptr(), index),
                Self::MissingSsboSize(index) => fprintf(file, c"mfv3d csd: size of unbound SSBO %u\n".as_ptr(), index),
                Self::NoShared => fprintf(file, c"mfv3d csd: shared memory used but the program declares none\n".as_ptr()),
                Self::NoSpill => fprintf(file, c"mfv3d csd: spill offset without a spill buffer\n".as_ptr()),
                Self::Unsupported(kind, data) => fprintf(file, c"mfv3d csd: unsupported uniform type %u (data 0x%x)\n".as_ptr(), kind, data),
                Self::TooManyBuffers => fprintf(file, c"mfv3d csd: more than %u buffers\n".as_ptr(), MAX_JOB_BOS as u32),
                Self::Submission(groups, size, shared, count) => fprintf(file, c"mfv3d csd: the kernel refused or failed the job (%u workgroups of %u, %u shared bytes, %u BOs)\n".as_ptr(), groups, size, shared, count),
            };
        }
    }
}

/// # Safety
/// A non-null pointer must designate live BO metadata whose handle, VA,
/// synchronization policy and mapping are stable for these field reads.
unsafe fn resource(bo: *const Buffer) -> Option<Resource> {
    if bo.is_null() {
        return None;
    }
    // SAFETY: Read only fields retained during dispatch. Other fields such
    // as the upload range may be managed separately.
    unsafe {
        Some(Resource {
            handle: (*bo).handle,
            offset: (*bo).offset,
            size: (*bo).size,
            mapped: !(*bo).map.is_null(),
            client_mapped: (*bo).client_mapped,
            no_sync: (*bo).no_sync,
            no_post_sync: (*bo).no_post_sync,
        })
    }
}

/// # Safety
/// The dispatch retains all BOs referenced by the program, with stable
/// metadata as required by resource. The compiler may name an unbound slot.
unsafe fn lookup(dispatch: &Dispatch, binding: Binding) -> Option<Slot> {
    let (bo, offset, size, writable) = match binding {
        Binding::Ubo(i) => (
            *dispatch.ubo_bo.get(i)?,
            dispatch.ubo_offset[i],
            dispatch.ubo_size[i],
            false,
        ),
        Binding::Ssbo(i) => (
            *dispatch.ssbo_bo.get(i)?,
            dispatch.ssbo_offset[i],
            dispatch.ssbo_size[i],
            dispatch.ssbo_readonly_mask & (1 << i) == 0,
        ),
    };
    Some(Slot {
        // SAFETY: The pointer comes from the checked slot in the caller's bindings.
        resource: unsafe { resource(bo) }?,
        offset,
        size,
        writable,
    })
}

/// # Safety
/// Supply an exclusive scratch slot of a live device. Its current allocation
/// must be idle and exclusively owned by that slot, or null. The caller
/// serializes all compute dispatches and device destruction.
unsafe fn scratch(
    dev: *mut Device,
    slot: *mut *mut Buffer,
    size: u32,
    name: &CStr,
    mapped: bool,
) -> *mut Buffer {
    // SAFETY: The slot is initialized and any previous GPU use has retired.
    let previous = unsafe { *slot };
    // SAFETY: The slot retains this allocation until replacement succeeds.
    if !previous.is_null() && unsafe { (*previous).size } >= size {
        return previous;
    }
    // SAFETY: The device allocator copies the name and returns an owned BO or null.
    let next = unsafe { allocate_buffer(dev, size, name.as_ptr(), mapped) };
    if !next.is_null() {
        // SAFETY: Retire the old BO only once replacement has succeeded.
        unsafe {
            release_buffer(dev, previous);
            *slot = next;
        }
    }
    next
}

/// # Safety
/// The caller owns the device's scratch slots for the
/// entire dispatch and retains the program plus all active resource bindings.
unsafe fn run(dev: *mut Device, raw: *const Dispatch) -> Result<(), Error> {
    if dev.is_null() {
        return Err(Error::Invalid);
    }
    // SAFETY: A live device supplies an immutable backend table.
    let ops = unsafe { &*(*dev).ops };
    let submit = ops.submit_csd.ok_or(Error::Invalid)?;
    // SAFETY: The caller supplies null or a complete, immutable descriptor
    // and pipeline. No pointer here aliases the scratch slots.
    let dispatch = unsafe { raw.as_ref() }.ok_or(Error::Invalid)?;
    // SAFETY: The dispatch retains the pipeline until submission returns.
    let pipeline = unsafe { dispatch.pipeline.as_ref() }.ok_or(Error::Invalid)?;
    // SAFETY: A compiled pipeline owns its code buffer.
    let code = unsafe { resource(pipeline.cs.bo) }.ok_or(Error::Invalid)?;
    if dispatch.count.contains(&0) {
        return Ok(());
    }
    if pipeline.cs.prog_data.is_null() {
        return Err(Error::Invalid);
    }
    // SAFETY: Device info and the compiled compute program are immutable.
    let info = unsafe { &*(*dev).devinfo };
    // SAFETY: The metadata comes from the retained compute pipeline.
    let program = unsafe { &*pipeline.cs.prog_data.cast::<ComputeData>() };
    let plan = program.plan(info, dispatch.count)?;
    let need = plan.uniform_bytes + STATE_BYTES;
    // SAFETY: The compiler serializes scratch reuse and device teardown.
    let uniform_bo = unsafe { scratch(dev, &raw mut (*dev).csd_unif_bo, need, c"csd_unif", true) };
    // SAFETY: The scratch slot owns this allocation until the next dispatch.
    let uniforms = unsafe { resource(uniform_bo) }.ok_or(Error::UniformAllocation(need))?;
    if !uniforms.mapped || uniforms.size < need {
        return Err(Error::UniformAllocation(need));
    }
    // SAFETY: The exclusive, page-aligned mapping covers the checked span.
    // Initialize it before lending any typed slices into it.
    let map = unsafe {
        let map = (*uniform_bo).map.cast::<u8>();
        map.write_bytes(0, need as usize);
        map
    };

    let mut job = Job::new();
    job.add(code, false);
    job.add(uniforms, false);
    let mut shared = None;
    if program.shared_size != 0 {
        // SAFETY: The second scratch slot has the same lifetime as the first.
        // Shader entry zeroes shared memory, so this allocation stays unmapped.
        let bo = unsafe {
            scratch(
                dev,
                &raw mut (*dev).csd_shared_bo,
                plan.shared_bytes,
                c"csd_shared",
                false,
            )
        };
        // SAFETY: The device retains the shared BO on success.
        let buffer = unsafe { resource(bo) }.ok_or(Error::SharedAllocation(
            program.shared_size,
            plan.shared_groups,
        ))?;
        job.add(buffer, false);
        shared = Some(buffer.offset);
    }
    // SAFETY: A non-null spill BO is retained by the pipeline.
    let spill = unsafe { resource(pipeline.spill_bo) };
    if let Some(bo) = spill {
        job.add(bo, false);
    }

    let mut textures = [Texture::default(); MAX_TEXTURES];
    let count = (dispatch.num_textures as usize).min(MAX_TEXTURES);
    let state_base = uniforms.offset.wrapping_add(plan.uniform_bytes);
    // SAFETY: The state tail is inside the checked, exclusive scratch mapping.
    let state = unsafe {
        slice::from_raw_parts_mut(
            map.add(plan.uniform_bytes as usize)
                .cast::<MaybeUninit<u8>>(),
            STATE_BYTES as usize,
        )
    };
    let mut commands = Commands::new(state, 0);
    for (target, binding) in textures[..count].iter_mut().zip(&dispatch.textures) {
        // SAFETY: Each active texture binding retains its descriptor and BO.
        let surface = unsafe { binding.surface.as_ref() }.ok_or(Error::Invalid)?;
        // SAFETY: The texture BO metadata stays stable during command encoding.
        let bo = unsafe { resource(surface.bo) }.ok_or(Error::Invalid)?;
        let offsets = binding.emit(
            &mut commands,
            surface,
            bo.offset.wrapping_add(surface.offset),
        );
        *target = Texture {
            texture: state_base.wrapping_add(offsets.texture),
            sampler: state_base.wrapping_add(offsets.sampler),
            width: surface.width,
            height: surface.height,
            levels: surface.levels,
        };
        job.add(bo, false);
    }
    if commands.failed {
        return Err(Error::Invalid);
    }

    let list = &program.base.uniforms;
    if list.count != 0 {
        if list.contents.is_null() || list.data.is_null() {
            return Err(Error::Invalid);
        }
        let count_words = list.count as usize;
        // SAFETY: Mesa owns two immutable arrays of count_words 32-bit elements.
        // The initialized output is aligned and fits before the state tail
        // by ComputeData::plan. It is disjoint from the two compiler arrays.
        let (kinds, data, output) = unsafe {
            (
                slice::from_raw_parts(list.contents.cast::<u32>(), count_words),
                slice::from_raw_parts(list.data.cast::<u32>(), count_words),
                slice::from_raw_parts_mut(map.cast::<u32>(), count_words),
            )
        };
        let input = Uniforms {
            textures: &textures[..count],
            counts: core::array::from_fn(|i| {
                if dispatch.all[i] != 0 {
                    dispatch.all[i]
                } else {
                    dispatch.count[i]
                }
            }),
            bases: dispatch.base,
            shared,
            spill: spill.map(|bo| bo.offset),
            spill_per_thread: pipeline.spill_size_per_thread,
        };
        for ((word, &kind), &value) in output.iter_mut().zip(kinds).zip(data) {
            *word = job.uniform(&input, kind, value, |binding| {
                // SAFETY: Only checked, active slots are read by lookup.
                unsafe { lookup(dispatch, binding) }
            })?;
        }
    }
    if dispatch.used_count != 0 {
        if dispatch.used.is_null() {
            return Err(Error::Invalid);
        }
        // SAFETY: The caller lends this pointer array and retains all BOs
        // referenced by GPU addresses until completion.
        let used = unsafe { slice::from_raw_parts(dispatch.used, dispatch.used_count as usize) };
        for &bo in used {
            // SAFETY: This entry comes from the retained used array.
            let bo = unsafe { resource(bo) }.ok_or(Error::Invalid)?;
            if !job.add(bo, dispatch.used_written) {
                return Err(Error::TooManyBuffers);
            }
        }
    }
    // SAFETY: The pinned Mesa helper only reads the live device info and
    // returns 1..=16 for the nonzero workgroup size verified by plan.
    let groups_per_sg = unsafe {
        v3d_csd_choose_workgroups_per_supergroup(
            info,
            program.can_use_supergroups != 0,
            program.base.has_control_barrier != 0,
            program.base.threads.into(),
            plan.groups,
            plan.group_size,
        )
    };
    if !(1..=16).contains(&groups_per_sg) {
        return Err(Error::Invalid);
    }
    job.configure(
        &plan,
        program,
        dispatch.count,
        groups_per_sg,
        code.offset.wrapping_add(pipeline.cs.code_offset),
        uniforms.offset,
    );
    let (synced, skipped) = job.sync_bytes(dispatch.not_first, dispatch.not_last);
    if synced != 0 || skipped != 0 {
        record_sync(0, synced, skipped, 0, 0);
    }
    // SAFETY: The backend consumes this descriptor during the call. CPU
    // writes have finished, the backend handles cache synchronization, and
    // the caller prevents reuse of scratch storage until the GPU is done.
    let submitted = unsafe {
        match ops.builtin() {
            Some(builtin) => (builtin.submit_csd)((*dev).backend, &job.submit),
            None => submit((*dev).backend, &job.submit),
        }
    };
    if submitted {
        Ok(())
    } else {
        Err(Error::Submission(
            plan.groups,
            plan.group_size,
            program.shared_size,
            job.submit.bo_handle_count,
        ))
    }
}

/// # Safety
/// Exclusively lend an initialized mf_compute_dispatch, the device and
/// its scratch slots. Retain the pipeline, bindings and BO mappings through
/// the synchronous dispatch. No other thread may reuse the descriptor.
#[cfg(not(test))]
pub unsafe fn run_slice(
    device: *mut c_void,
    dispatch: *mut c_void,
    base: [u32; 3],
    groups: [u32; 3],
    not_first: bool,
    not_last: bool,
    observe: impl FnOnce(&Dispatch),
) -> bool {
    let raw = dispatch.cast::<Dispatch>();
    // SAFETY: The compiler owns these writable slots and retains the
    // complete dispatch descriptor until the backend returns.
    unsafe {
        (*raw).base = base;
        (*raw).count = groups;
        (*raw).not_first = not_first;
        (*raw).not_last = not_last;
        observe(&*raw);
        dispatch_job(device.cast(), raw)
    }
}

#[cfg(all(not(test), feature = "compiler-test"))]
impl Dispatch {
    /// Read the selected pipeline and actual dispatch extents just before CSD
    /// submission. The complete grid can be larger than the current slice.
    pub fn submitted_grid(&self) -> (*const c_void, [u32; 3], [u32; 3], [u32; 3]) {
        (self.pipeline.cast(), self.base, self.count, self.all)
    }
}

/// # Safety
/// Lend a live device and matching pipeline and bindings through the
/// synchronous dispatch. Serialize access to the device scratch slots.
unsafe fn dispatch_job(dev: *mut Device, dispatch: *const Dispatch) -> bool {
    // SAFETY: This caller retains all dispatch inputs through completion.
    match unsafe { run(dev, dispatch) } {
        Ok(()) => true,
        Err(error) => {
            error.report();
            false
        }
    }
}

/// # Safety
/// All buffers must belong to dev and cover every thread of the supplied
/// diagnostic pipeline. Retain mappings and serialize device use through
/// the synchronous dispatch. A non-null uniform supplies at least 16 bytes.
#[cfg(all(feature = "diagnostic", not(test)))]
pub(crate) unsafe fn dispatch_diagnostic(
    dev: *mut Device,
    pipeline: &ComputePipeline,
    groups: u32,
    buffers: [*mut Buffer; 3],
    uniform: *mut Buffer,
) -> bool {
    // SAFETY: A zero descriptor has no active bindings. All fields are
    // integers, bools, floats or nullable pointers as in mf_compute_dispatch.
    let mut dispatch: Dispatch = unsafe { core::mem::zeroed() };
    dispatch.pipeline = pipeline;
    dispatch.count = [groups, 1, 1];
    dispatch.ssbo_bo[..3].copy_from_slice(&buffers);
    if !uniform.is_null() {
        dispatch.ubo_bo[1] = uniform;
        dispatch.ubo_size[1] = 16;
    }
    // SAFETY: The local descriptor only references the caller's retained BOs.
    unsafe { dispatch_job(dev, &dispatch) }
}
