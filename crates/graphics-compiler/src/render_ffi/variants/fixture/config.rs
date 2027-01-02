//! The configuration workload retains the compiler's actual translation,
//! variant and field operations. Only native Mesa storage stays opaque.
use super::super::{Fields, config_key, ensure, values_key};
use super::{Context, Entry, Frame, Pipeline, VariantKey, ops};
use crate::pass_ffi::ConfigState;
use crate::render_ffi::pipeline::{PipelineStorage, pthread_self};
use crate::schedule::{Translation, Variant};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr;

const _: () = {
    assert!(size_of::<Frame<1032>>() == 1032 && align_of::<Frame<1032>>() == 8);
    assert!(size_of::<Frame<32>>() == 32 && align_of::<Frame<32>>() == 8);
};

// SAFETY: Private native entries prepare the opaque rp_fragment and
// save/restore its owner's packed blob without transferring the allocation.
unsafe extern "C" {
    fn pectin_fixture_fragment(
        storage: *mut Frame<1032>,
        pipeline: Pipeline,
        key: &VariantKey,
        fields: &mut *const Fields,
        count: &mut u32,
        cacheable: &mut bool,
    ) -> *mut *mut c_void;
    fn pectin_fixture_save(pipeline: Pipeline, saved: *mut Frame<32>, hide: bool);
    fn pectin_fixture_restore(pipeline: Pipeline, saved: *const Frame<32>);
}

pub(crate) fn now_us() -> u64 {
    (ops().lenders.now)()
}

pub(crate) struct Configuration(Context<'static>);

impl Configuration {
    /// # Safety
    /// Retain this pipeline for every operation. Wait for translation before
    /// reading fields, predicting a key or preparing a fragment.
    pub(crate) unsafe fn retained(pipeline: Pipeline) -> Self {
        Self(Context {
            lookup: ops().lenders.lookup,
            pipeline,
            error: ptr::null_mut(),
            size: 0,
        })
    }

    pub(crate) fn ensure(&self, error: &mut [u8]) -> bool {
        let mut job = MaybeUninit::<Frame<1776>>::uninit();
        // SAFETY: The native job stays on this stack through the last wait.
        unsafe {
            ensure(
                ops(),
                self.0.pipeline,
                error.as_mut_ptr().cast(),
                error.len(),
                job.as_mut_ptr().cast(),
            )
        }
    }

    pub(crate) fn predicted_key(&self) -> Option<VariantKey> {
        let mut key = MaybeUninit::uninit();
        if !self.0.predict(ops(), &mut key) {
            return None;
        }
        // SAFETY: Prediction initialized every byte of this key.
        Some(unsafe { key.assume_init() })
    }

    pub(crate) fn config_key(&self, state: &ConfigState) -> VariantKey {
        // SAFETY: VariantKey is an integer-only record. The live draw state
        // owns the complete configuration array, including the unused tail.
        unsafe {
            let mut key = core::mem::zeroed();
            let config = (self.0.lookup.config)(state.raw());
            config_key(&mut key, config.size, &*config.bytes, config.stencil);
            key
        }
    }

    pub(crate) fn counts(&self, state: &ConfigState) -> (u32, u32) {
        self.0.lock();
        // SAFETY: The lock pins the number of selected versions. The
        // translated stage owns its constant field count and the counter.
        let counts = unsafe {
            let inputs = (ops().values)(self.0.pipeline, state.raw());
            (inputs.count, *inputs.versions)
        };
        self.0.unlock();
        counts
    }

    /// # Safety
    /// Keep the bound inline bytes or contents readable through this call.
    pub(crate) unsafe fn specialize_key(&self, state: &ConfigState, key: &mut VariantKey) -> bool {
        // SAFETY: The field table is published and the caller retains the
        // initialized prefix of each selected buffer until return.
        unsafe {
            let inputs = (ops().values)(self.0.pipeline, state.raw());
            values_key(key, &*inputs.fields, inputs.count, &*inputs.buffers)
        }
    }

    /// # Safety
    /// Borrow initialized bindings and their selected bytes through the
    /// synchronous lookup. The asynchronous job gets an owned key.
    pub(crate) unsafe fn select(&self, state: &ConfigState, general: &VariantKey) -> Entry {
        self.0.values(ops(), state.raw(), general)
    }

    pub(crate) fn variants(&self) -> (usize, bool) {
        self.0.lock();
        let mut count = 0;
        let mut busy = false;
        // SAFETY: Only the locked traversal borrows these entries and keys.
        for (entry, _) in unsafe { self.0.entries() } {
            count += 1;
            busy |= !matches!(self.0.status(entry).0, Variant::Done);
        }
        self.0.unlock();
        (count, busy)
    }

    /// # Safety
    /// The synchronous configured pipeline has no concurrent users when
    /// its template is hidden. Consume the private NIR root in inspect.
    pub(crate) unsafe fn fragment<T>(
        &self,
        key: &VariantKey,
        hide: Option<bool>,
        inspect: impl FnOnce(*mut c_void) -> T,
    ) -> T {
        let mut saved = MaybeUninit::<Frame<32>>::uninit();
        let mut frame = MaybeUninit::<Frame<1032>>::uninit();
        let mut fields = ptr::null();
        let (mut count, mut cacheable) = (0, false);
        // SAFETY: The compiler borrows each stationary struct through the
        // final call. Save and restore even the non-hidden configurations.
        unsafe {
            if let Some(hide) = hide {
                pectin_fixture_save(self.0.pipeline, saved.as_mut_ptr(), hide);
            }
            let shader = pectin_fixture_fragment(
                frame.as_mut_ptr(),
                self.0.pipeline,
                key,
                &mut fields,
                &mut count,
                &mut cacheable,
            );
            ops()
                .fragments
                .specialize(frame.as_mut_ptr().cast(), key, cacheable, &*fields, count);
            let result = inspect(*shader);
            if hide.is_some() {
                pectin_fixture_restore(self.0.pipeline, saved.as_ptr());
            }
            result
        }
    }

    /// # Safety
    /// Only the priority workload's detached compile thread may claim and
    /// publish this already translated pipeline.
    pub(crate) unsafe fn publish(&self, state: Translation) {
        self.0.lock();
        let running = matches!(state, Translation::Running);
        // SAFETY: The pipeline mutex covers the translation state and the
        // identity of the thread performing the translation.
        unsafe {
            (*self.0.pipeline.cast::<PipelineStorage>()).xlate = state as i32;
            if running {
                (*self.0.pipeline.cast::<PipelineStorage>()).runner = pthread_self();
            }
            PipelineStorage::notify(self.0.pipeline);
        }
        self.0.unlock();
    }
}
