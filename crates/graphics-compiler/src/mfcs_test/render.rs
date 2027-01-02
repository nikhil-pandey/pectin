//! Synchronous render pass lifetime and the RG16Uint jump flood workload.
use super::{Error, Ptr, Run, message, read};
use crate::pass::{Texture, creation::Descriptor as Pass};
use crate::pass_ffi::DrawState;
use crate::render_ffi::Descriptor;
use core::ffi::c_int;
use core::ptr::NonNull;

// SAFETY: The native pipeline copies the AIR descriptors at creation.
// A successful begin owns one pass until aborted or consumed by end.
unsafe extern "C" {
    fn mfrp_pipeline_create(desc: &Descriptor, error: *mut u8, capacity: usize) -> Ptr;
    fn mfrp_pipeline_destroy(pipeline: Ptr);
    fn mfrp_pass_begin(desc: &Pass, error: *mut u8, capacity: usize) -> Ptr;
    fn mfrp_pass_abort(pass: Ptr);
    fn mfrp_pass_end(pass: Ptr, gpu_us: &mut u64, error: *mut u8, capacity: usize) -> c_int;
}

pub(super) struct Pipeline(NonNull<core::ffi::c_void>);

impl Pipeline {
    /// # Safety
    /// Retain the descriptor's stage names, AIR and constants during creation.
    pub(super) unsafe fn create(desc: &Descriptor, error: &mut Error) -> Option<Self> {
        // SAFETY: All descriptor inputs remain stationary for translation.
        let ptr = unsafe { mfrp_pipeline_create(desc, error.as_mut_ptr(), error.len()) };
        NonNull::new(ptr).map(Self)
    }

    pub(super) fn raw(&self) -> Ptr {
        self.0.as_ptr()
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // SAFETY: Each successful creation has one owner through the last draw.
        unsafe { mfrp_pipeline_destroy(self.raw()) }
    }
}

/// # Safety
/// Supply the native pass descriptor and live mappings for the begin
/// probe. An unexpectedly successful pass is aborted without drawing.
pub(super) unsafe fn refused(desc: &Pass, error: &mut Error) -> bool {
    // SAFETY: The caller lends the descriptor and mappings during begin.
    let pass = unsafe { mfrp_pass_begin(desc, error.as_mut_ptr(), error.len()) };
    if pass.is_null() {
        return true;
    }
    // SAFETY: Successful begin returned a uniquely owned open pass.
    unsafe { mfrp_pass_abort(pass) };
    false
}

/// # Safety
/// Retain all attachment mappings, pipelines and draw resources until
/// pass completion. The closure borrows the open pass only during encoding.
pub(super) unsafe fn encode(
    desc: &Pass,
    error: &mut Error,
    draw: impl FnOnce(Ptr, &mut Error) -> bool,
) -> Option<u64> {
    // SAFETY: The descriptor and mappings remain live for the whole pass.
    let pass = unsafe { mfrp_pass_begin(desc, error.as_mut_ptr(), error.len()) };
    if pass.is_null() {
        return None;
    }
    if !draw(pass, error) {
        // SAFETY: Abort consumes this open pass after the first failed draw.
        unsafe { mfrp_pass_abort(pass) };
        return None;
    }
    let mut us = 0;
    // SAFETY: End consumes the open pass, even if submission fails.
    let ok = unsafe { mfrp_pass_end(pass, &mut us, error.as_mut_ptr(), error.len()) };
    (ok != 0).then_some(us)
}

pub(super) fn rg16(run: &Run) -> c_int {
    let (Some(vs), Some(fs)) = (read(c"seed_vs.bc"), read(c"seed_fs.bc")) else {
        eprintln!("Run rg16_capture first in the current directory.");
        return 2;
    };
    let mut desc = Descriptor::target_fixture(&vs, c"seed_vs", c"seed_fs", 63, None);
    desc.split_fragment(&fs);
    let mut error = [0; 512];
    // SAFETY: Both AIR blobs and static names outlive the pipeline.
    let pipeline = unsafe { Pipeline::create(&desc, &mut error) };
    let source = run.buffer(16384, c"seeds");
    let destination = run.buffer(16384, c"jump");
    let (Some(pipeline), Some(mut source), Some(destination)) = (pipeline, source, destination)
    else {
        eprintln!("RG16Uint setup failed {}", message(&error));
        return 1;
    };
    let seeds: Vec<u8> = (0..4096u32)
        .flat_map(|i| i.wrapping_mul(0x9e3779b9).to_ne_bytes())
        .collect();
    source.write(&seeds);
    let (handle, va) = destination.address();
    let pass = Pass::color_fixture(handle, va, 63, 64, 256, 0);
    let mut draw = DrawState::new(pipeline.raw(), 64, 64, 4, 4);
    let (handle, va) = source.address();
    draw.texture(
        3,
        Texture {
            handle,
            va,
            width: 64,
            height: 64,
            pitch: 256,
            pixel_format: 63,
            ..Texture::default()
        },
    );
    // SAFETY: Both BOs and the pipeline outlive the pass and its one draw.
    let result = unsafe { encode(&pass, &mut error, |pass, err| draw.submit(pass, err)) };
    let mut ok = result.is_some();
    if let Some(us) = result {
        if run.hardware {
            // SAFETY: The source was initialized before dispatch. The draw
            // clears and stores the whole destination before the CPU reads it.
            let (input, output) = unsafe { (source.bytes(), destination.bytes()) };
            let mut bad = 0;
            for (i, (seed, pixel)) in input
                .as_chunks::<4>()
                .0
                .iter()
                .zip(output.as_chunks::<4>().0.iter())
                .enumerate()
            {
                let seed = u32::from_ne_bytes(*seed);
                let got = u32::from_ne_bytes(*pixel);
                let expected = (seed >> 16) | ((seed ^ 1) << 16);
                if got != expected {
                    bad += 1;
                    if bad <= 3 {
                        println!("pixel {i}: got {got:08x} expected {expected:08x}");
                    }
                }
            }
            println!("RG16Uint: {bad} of 4096 wrong ({us} us)");
            ok = bad == 0;
        }
    } else {
        eprintln!("RG16Uint draw failed {}", message(&error));
    }
    drop(pipeline);
    drop(source);
    drop(destination);
    c_int::from(!ok)
}
