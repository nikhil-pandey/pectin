//! A synchronous compute dispatch. The eight boxes have independent variants
//! and timing records but share their validated resources, scratch and shadows.
use super::{bindings::Bindings, cache, metadata::Storage, startup};
use crate::compiler::{self, BUFFERS, RunResult, WorkgroupBox, prepare::VariantKey};
use crate::shadow_ffi::{Compute, Output};
use crate::texture::SLOTS;
use crate::texture::tmu::Binding;
use crate::tmu_ffi::ComputeResources;
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler::{ComputeDispatch, RenderQueue, run_slice};

// The compiler lock serializes every access to the original process-wide
// wrapper array. Leave inactive slots untouched across dispatches.
static mut WRAPPERS: MaybeUninit<[Buffer; BUFFERS + SLOTS]> = MaybeUninit::zeroed();

pub(super) struct Submission {
    pub(super) pipeline: *mut Storage,
    pub(super) dispatch: *mut ComputeDispatch,
    pub(super) shadows: *mut Compute,
    pub(super) output: Output,
    pub(super) variants: [Cell<*mut c_void>; 8],
}

impl Submission {
    /// # Safety
    /// Retain the pipeline under the compiler lock. Resolve sequentially
    /// with exclusive access to the diagnostic and the selected output slot.
    pub(super) unsafe fn resolve(&self, index: u32, key: &VariantKey) -> bool {
        let (error, capacity) = self.output.diagnostic();
        let mut cursor = cache::Cursor::new();
        // SAFETY: Keep the context stationary and the key live until the
        // lookup finishes. Each planned index has a dedicated result slot.
        unsafe {
            let request = cursor.request(
                self.pipeline.cast(),
                key,
                error,
                capacity,
                self.variants[index as usize].as_ptr(),
            );
            request.resolve(key, cache::operations())
        }
    }

    /// # Safety
    /// Hold the compiler lock after every required box has compiled. Retain
    /// the validated bindings, active variants and 64 KiB mapped scratch.
    /// Only this job may access its dispatch, scratch or wrapper slots.
    pub(super) unsafe fn resources(
        &self,
        state: &startup::State,
        bindings: &Bindings,
    ) -> ComputeResources {
        let (error, capacity) = self.output.diagnostic();
        // SAFETY: The first variant has the same texture state, swizzles
        // and imageblock dimensions as the remaining boxes. Borrow only
        // the immutable fields so later timing updates stay disjoint.
        unsafe {
            let first = self.variants[0].get().cast::<cache::Node>();
            let key = &(*first).key;
            let metadata = &(*self.pipeline).metadata;
            let scratch = *state.scratch;
            ComputeResources {
                words: (*scratch).map.cast(),
                textures: &bindings.textures,
                buffers: &bindings.buffers,
                samplers: &key.samplers,
                swizzles: &key.swizzles,
                units: (&raw const (*first).units).cast(),
                fetches: &raw const (*first).fetches,
                count: (*first).unit_count,
                written: metadata.usage.buf_write_mask,
                width: key.width,
                height: key.height,
                writes_addresses: metadata.info.writes_addresses(),
                logging: !(*state.stream).is_null(),
                dispatch: self.dispatch,
                scratch,
                wrappers: (&raw mut WRAPPERS).cast(),
                error,
                capacity,
            }
        }
    }

    /// # Safety
    /// The initialized dispatch is exclusive. The selected shadow slot
    /// owns a completed copy and remains pinned through the last slice.
    pub(super) unsafe fn bind(&self, unit: u32, slot: u32, binding: &Binding) {
        // SAFETY: The validated unit and shadow counts fit both tables.
        unsafe {
            let shadow = self.shadows.add(slot as usize);
            (*self.dispatch).bind_texture(
                unit as usize,
                &raw const (*shadow).destination,
                &binding.state,
            );
        }
    }

    /// # Safety
    /// Hold the compiler lock with every binding published. The resolved
    /// program and bound resources remain live through the final slice.
    /// Only this box may update its timing fields until submission returns.
    pub(super) unsafe fn run(
        &self,
        device: *mut c_void,
        queue: &RenderQueue,
        index: u32,
        region: WorkgroupBox,
    ) -> RunResult {
        let node = self.variants[index as usize].get().cast::<cache::Node>();
        // SAFETY: Only compiled nodes are selected. The dispatch and timing
        // slots are exclusive even if the next box reuses this variant.
        let (physical, uneven, estimate, peak) = unsafe {
            let physical = (*self.dispatch).select(&(*node).program);
            (
                physical,
                (*node).uneven,
                (*node).us_per_group,
                (*node).peak_us,
            )
        };
        let result = compiler::run(region, physical, uneven, estimate, peak, |slice| {
            // SAFETY: Each synchronous slice uses the selected program and
            // current device. Read the active client's timing only on success.
            unsafe {
                run_slice(
                    device,
                    self.dispatch.cast(),
                    slice.base,
                    slice.groups,
                    slice.not_first != 0,
                    slice.not_last != 0,
                    #[cfg(all(native_pipeline_test, feature = "comparison"))]
                    crate::pipeline_test::partial_groups::observe,
                    #[cfg(not(all(native_pipeline_test, feature = "comparison")))]
                    |_| {},
                )
                .then(|| queue.last_job_us())
            }
        });
        // SAFETY: Return timing to the same locked node even on failure.
        unsafe {
            (*node).us_per_group = result.us_per_wg;
            (*node).peak_us = result.peak_us;
        }
        result
    }
}
