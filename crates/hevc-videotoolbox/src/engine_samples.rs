//! The worker owns the replay list. A queued input owns its link, while the
//! software decoder can retain the same allocation and update its result fields.
#![allow(
    unsafe_code,
    reason = "Share the intrusive, reference-counted kept.h allocations"
)]

use super::{Kept, List, Sample, Sets, kept_new, kept_retain, kept_sets_add, kept_sets_release};
use crate::kept;
use core::ffi::c_void;
use core::mem::zeroed;
use core::ops::Deref;

#[derive(Default)]
pub(crate) struct Snapshot(*mut Sets);

impl Snapshot {
    pub fn add(&mut self, nal: &[u8]) -> bool {
        // SAFETY: Exclusive owner of the slot. The NAL is live through the copy.
        unsafe { kept_sets_add(&mut self.0, nal.as_ptr(), nal.len()) }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_null()
    }

    pub fn complete(&self) -> bool {
        // SAFETY: Self holds a reference to the immutable sorted keys until return.
        let Some(sets) = (unsafe { self.0.as_ref() }) else {
            return false;
        };
        let mut types = 0;
        for key in sets.key.iter().take(sets.count as usize) {
            types |= 1 << ((key >> 8) - 32);
        }
        types == 7
    }

    pub fn with_probe<T>(&self, length: u32, open: impl FnOnce(*const c_void) -> T) -> T {
        // SAFETY: All fields accept zero and software_open only reads length,
        // sets and the zeroed format. The snapshot stays live for the call.
        let mut first: Kept = unsafe { zeroed() };
        first.length = length;
        first.sets = self.0;
        open((&raw const first).cast())
    }

    fn retain(&self) -> *mut Sets {
        // SAFETY: The owned reference keeps the immutable snapshot alive.
        if let Some(s) = unsafe { self.0.as_ref() } {
            super::retain_reference(&s.refs);
        }
        self.0
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: We exclusively return this reference, or null for an empty set.
        unsafe { kept_sets_release(self.0) }
    }
}

pub(crate) struct Input(Sample);

impl Input {
    pub fn new(data: &[u8], length: u32) -> Option<Self> {
        // SAFETY: The input slice covers all bytes copied by kept_new.
        let raw = unsafe { kept_new(data.as_ptr(), data.len(), length) };
        (!raw.is_null()).then(|| Self(Sample(raw)))
    }

    pub fn prepare(self, sets: &Snapshot, number: u64, reset: bool) -> Queued {
        // SAFETY: No callback or list has seen this fresh sample. Its header
        // takes ownership of the additional reference returned by retain.
        unsafe {
            (*self.0.0).sets = sets.retain();
            (*self.0.0).number = number;
            (*self.0.0).reset = reset;
        }
        Queued(Held { sample: self.0 })
    }
}

// Only this unique handle can transfer the sample's intrusive link into History.
pub(crate) struct Queued(Held);

impl Deref for Queued {
    type Target = Held;
    fn deref(&self) -> &Held {
        &self.0
    }
}

impl Queued {
    pub fn describe(&mut self, [width, height, depth, full_range, left, top]: [u32; 6]) {
        // SAFETY: The feed side fills the visible area before enqueue. These
        // fields remain constant once the worker receives the sample.
        unsafe {
            let k = self.sample.0;
            (*k).width = width;
            (*k).height = height;
            (*k).depth = depth;
            (*k).full_range = full_range;
            (*k).left = left;
            (*k).top = top;
        }
    }
}

pub(crate) struct Held {
    sample: Sample,
}

impl Held {
    pub fn address(&self) -> *mut c_void {
        self.sample.0.cast()
    }
    pub fn kind(&self) -> u32 {
        self.sample.kind()
    }
    pub fn reset(&self) -> bool {
        self.sample.reset()
    }

    pub fn retain(&self) -> Self {
        Self {
            // SAFETY: The parent reference lives through this atomic increment.
            sample: Sample(unsafe { kept_retain(self.sample.0) }),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        // SAFETY: The sample holds its own reference until after this increment.
        let sets = unsafe { (*self.sample.0).sets };
        // SAFETY: Non-null snapshots are immutable apart from the atomic count.
        if let Some(s) = unsafe { sets.as_ref() } {
            super::retain_reference(&s.refs);
        }
        Snapshot(sets)
    }

    pub fn matches(&self, sets: &Snapshot) -> bool {
        // SAFETY: The identity is fixed by prepare before the worker can see it.
        unsafe { (*self.sample.0).sets == sets.0 }
    }

    pub fn layers(&self) -> Option<u32> {
        // SAFETY: The sample retains the immutable snapshot, if present.
        unsafe { (*self.sample.0).sets.as_ref().map(|s| s.layers) }
    }

    pub fn number(&self) -> u64 {
        // SAFETY: prepare set the immutable sample number before handoff.
        unsafe { (*self.sample.0).number }
    }

    pub fn size(&self) -> usize {
        // SAFETY: The payload length never changes after allocation.
        unsafe { (*self.sample.0).size }
    }

    pub fn flags(&self) -> kept::Flags {
        // SAFETY: Read only classification fields fixed by kept_new. In
        // particular, never borrow the header across writes by software_give.
        unsafe {
            let k = self.sample.0;
            kept::Flags {
                kind: (*k).kind,
                broken: (*k).broken,
                temporal: (*k).temporal,
                disposable: (*k).disposable,
                joins: (*k).joins,
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct History(List);

impl History {
    pub fn add(&mut self, sample: Queued) {
        kept::add(&mut self.0, sample.0.sample);
    }

    pub fn lose(&mut self) {
        self.0.clear(true);
    }

    pub fn last_matches(&self, sample: &Held) -> bool {
        // SAFETY: The list owns every linked sample. Borrow only the immutable
        // set pointers since decoder callbacks may still update image fields.
        unsafe { !self.0.last.is_null() && (*self.0.last).sets == (*sample.sample.0).sets }
    }

    pub fn iter(&self) -> impl Iterator<Item = Held> + '_ {
        let mut next = self.0.first;
        core::iter::from_fn(move || {
            if next.is_null() {
                return None;
            }
            // SAFETY: The list is borrowed for the iteration and exclusively
            // owns each link. The returned reference can outlive this borrow.
            unsafe {
                let sample = Held {
                    sample: Sample(kept_retain(next)),
                };
                next = (*next).next;
                Some(sample)
            }
        })
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.0.clear(false)
    }
}
