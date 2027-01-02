//! Stationary jobs and synchronous rendering for the GPU diagnostic.

use super::{Buffer, Context, Pipeline, Surface, calloc, free};
use crate::abi::SubmitCl;
use crate::job::{draw, render};
use crate::job_ffi;
use core::ffi::c_void;
use core::ptr::{NonNull, null, null_mut};

#[derive(Clone, Copy)]
pub struct Index<'a> {
    pub buffer: &'a Buffer<'a>,
    pub bytes: u32,
    pub wide: bool,
    pub base: i32,
    pub ccw: bool,
}

#[derive(Clone, Copy)]
pub struct Depth {
    pub write: bool,
    pub always: bool,
}

#[derive(Clone, Copy)]
pub struct Stencil {
    pub replace: bool,
    pub reference: u8,
}

#[derive(Clone, Copy)]
pub struct Draw<'a> {
    pub pipe: &'a Pipeline<'a>,
    pub vertices: &'a Buffer<'a>,
    pub stride: u32,
    pub offset: u32,
    pub size: [u32; 2],
    pub first: u32,
    pub count: u32,
    pub texture: Option<&'a Surface<'a>>,
    pub linear: bool,
    pub uniform: Option<&'a Buffer<'a>>,
    pub index: Option<Index<'a>>,
    pub depth: Option<Depth>,
    pub stencil: Option<Stencil>,
}

impl<'a> Draw<'a> {
    pub fn quad(pipe: &'a Pipeline<'a>, vertices: &'a Buffer<'a>, size: [u32; 2]) -> Self {
        Self {
            pipe,
            vertices,
            size,
            stride: 16,
            offset: 8,
            first: 0,
            count: 6,
            texture: None,
            linear: false,
            uniform: None,
            index: None,
            depth: None,
            stencil: None,
        }
    }
}

struct Commands {
    job: render::Job,
    submit: SubmitCl,
}

pub struct Job<'a> {
    context: &'a Context,
    // The command lists point back to the job. Moving this owner must never
    // move the job itself, including during cleanup after partial setup.
    commands: NonNull<Commands>,
}

impl Context {
    /// # Safety
    /// All attachments and draws must use this context. The vertex, index
    /// and texture layouts must match the programs and fit their BOs.
    /// Prevent concurrent use of these resources through retirement.
    pub unsafe fn encode<'a>(
        &'a self,
        color: Option<&'a Surface<'a>>,
        clear: Option<&[f32; 4]>,
        depth: Option<&'a Surface<'a>>,
        format: u32,
        store: bool,
        draws: &[Draw<'a>],
    ) -> Option<Job<'a>> {
        // SAFETY: The caller retains the attachments and draw resources.
        unsafe { self.encode_checked(color, clear, depth, format, store, draws) }.ok()
    }

    /// Report the first failed encoding step for offline workloads.
    ///
    /// # Safety
    /// Follow the attachment, layout and exclusive access rules of encode.
    pub unsafe fn encode_checked<'a>(
        &'a self,
        color: Option<&'a Surface<'a>>,
        clear: Option<&[f32; 4]>,
        depth: Option<&'a Surface<'a>>,
        format: u32,
        store: bool,
        draws: &[Draw<'a>],
    ) -> Result<Job<'a>, &'static str> {
        // The largest diagnostic pass contains two draws. No workload
        // splits a full control list across multiple jobs.
        if draws.len() > 2 || (color.is_none() && depth.is_none()) {
            return Err("begin");
        }
        // SAFETY: All fields of the job and submit records accept zero
        // bits. Drop can release a partially initialized job immediately.
        let raw = unsafe { calloc(1, size_of::<Commands>()) };
        let job = Job {
            context: self,
            commands: NonNull::new(raw.cast()).ok_or("begin")?,
        };
        let commands = job.commands.as_ptr();
        let dev = self.device.as_ptr();
        let zs = depth.map(Surface::image);
        const CLEAR: u32 = 2; // MF_LOAD_CLEAR
        // SAFETY: The new job owns its unpooled command lists exclusively.
        // The borrowed attachments outlive the job and clear is copied here.
        let encoded = unsafe { &raw mut (*commands).job };
        if let Some(color) = color {
            let load = if clear.is_some() { CLEAR } else { render::LOAD };
            // SAFETY: Color and clear are initialized and disjoint from the job.
            if !unsafe {
                job_ffi::setup::begin_color(
                    dev,
                    encoded,
                    null_mut(),
                    color.image(),
                    null(),
                    load,
                    clear.map_or(null(), core::ptr::from_ref),
                )
            } {
                return Err("begin");
            }
            if format != 0 {
                // SAFETY: Absent depth denotes transient storage. The caller
                // retains every supplied depth/stencil attachment.
                unsafe { job_ffi::render::set_zs(encoded, zs, format, load, store, 1., 0) }
            }
        } else {
            // SAFETY: Without a color target the checks above require a
            // retained depth attachment and the queue owns no earlier job.
            if !unsafe {
                job_ffi::setup::begin_depth(
                    dev,
                    encoded,
                    null_mut(),
                    zs.ok_or("begin")?,
                    CLEAR,
                    store,
                    (1., 0),
                )
            } {
                return Err("begin");
            }
        }

        for input in draws {
            let end = u64::from(input.first) + u64::from(input.count);
            if let Some(index) = input.index {
                let bytes = if index.wide { 4 } else { 2 };
                if end * bytes > u64::from(index.bytes)
                    || index.bytes as usize > index.buffer.word_count() * 4
                {
                    return Err("draw");
                }
            } else if end.saturating_mul(input.stride.into())
                > input.vertices.word_count() as u64 * 4
            {
                return Err("draw");
            }
            let draw = draw::Draw::diagnostic(input);
            // SAFETY: The exclusive job borrows the assembled draw only
            // during encoding. Its inputs stay live through synchronous use.
            if !unsafe { job_ffi::draw::encode(&mut *encoded, &draw) } {
                return Err("draw");
            }
        }
        // SAFETY: Setup initialized the job and the allocation includes a
        // separate submission record. No command mapping is in use yet.
        unsafe { job_ffi::finish::end(encoded, &raw mut (*commands).submit) }
            .then_some(job)
            .ok_or("end")
    }
}

impl Job<'_> {
    pub(crate) fn raw_commands(&self) -> (&render::Job, &SubmitCl) {
        // SAFETY: Both records are initialized and stationary until Drop.
        let commands = unsafe { self.commands.as_ref() };
        (&commands.job, &commands.submit)
    }

    pub fn references(&self, buffer: &Buffer<'_>) -> bool {
        let (job, _) = self.raw_commands();
        job.bos[..job.bo_count as usize].contains(&buffer.raw())
    }

    /// Borrow the job and submission for the native CLIF decoder.
    pub fn descriptors(&self) -> (*const c_void, *const c_void) {
        let (job, submit) = self.raw_commands();
        (
            core::ptr::from_ref(job).cast(),
            core::ptr::from_ref(submit).cast(),
        )
    }

    /// # Safety
    /// Submit only after successful command validation. Exclude conflicting
    /// access to every BO until synchronous completion.
    pub unsafe fn submit(&self) -> bool {
        // SAFETY: This job retains all resources until the backend finishes.
        unsafe {
            job_ffi::finish::submit(self.context.device.as_ptr(), &self.commands.as_ref().submit)
        }
    }

    pub fn tiles(&self, state: bool) -> Option<(u32, u32, impl Fn(usize) -> u32 + '_)> {
        // SAFETY: Successful setup owns both tile BOs for the job lifetime.
        let job = unsafe { &self.commands.as_ref().job };
        let bo = if state {
            job.tile_state
        } else {
            job.tile_alloc
        };
        // SAFETY: The initialized BO belongs to this job. Only a CPU-mapped
        // BO with natural alignment is eligible for readback.
        let bo = unsafe { bo.as_ref() }?;
        let map = bo.map.cast::<u32>();
        if map.is_null() || !map.is_aligned() {
            return None;
        }
        let bytes = bo.size;
        Some((bo.offset, bytes, move |i| {
            assert!(i < bytes as usize / 4);
            // SAFETY: The closure reads only aligned words in the live map.
            // GPU work completes before each blocking submission returns.
            unsafe { map.add(i).read_volatile() }
        }))
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        // SAFETY: No submission outlives this unpooled job. The destructor
        // also accepts a partially initialized job after allocation failure.
        unsafe {
            job_ffi::render::destroy(&mut self.commands.as_mut().job);
            free(self.commands.as_ptr().cast());
        }
    }
}
