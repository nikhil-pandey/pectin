//! Dependencies between an open desktop batch and a smaller incoming draw.
#![forbid(unsafe_code)]

#[derive(Clone, Copy)]
#[repr(C)]
pub struct SurfaceRef {
    pub handle: u32,
    pub(crate) surface_id: u32,
}

impl SurfaceRef {
    pub fn aliases(self, other: Self) -> bool {
        self.handle == other.handle || (self.surface_id != 0 && self.surface_id == other.surface_id)
    }
}

pub fn lets_pass(
    target: SurfaceRef,
    twin: u32,
    dst: SurfaceRef,
    reads: &[SurfaceRef],
    batch_reads_dst: impl FnOnce() -> bool,
    untouched: impl FnOnce() -> bool,
) -> bool {
    if dst.handle == 0 || dst.aliases(target) || dst.handle == twin || batch_reads_dst() {
        return false;
    }
    // Only the first input has a known read rectangle. Later aliases must wait.
    if reads.first().is_some_and(|r| r.aliases(target)) && !untouched() {
        return false;
    }
    !reads.iter().skip(1).any(|r| r.aliases(target))
}

#[repr(C)]
pub struct Batch {
    parked: bool,
    active: bool,
    draws: bool,
    failed: bool,
    second_store: bool,
    copy: bool,
    large_cache: bool,
    large_upload: bool,
}

impl Batch {
    #[cfg(not(feature = "comparison"))]
    pub(crate) fn snapshot(
        state: &crate::order::State<'_>,
        failed: bool,
        second_store: bool,
        copy: bool,
    ) -> Self {
        Self {
            parked: state.parked.active,
            active: state.open.active,
            draws: state.open.progress.draws != 0,
            failed,
            second_store,
            copy,
            large_cache: *state.cache,
            large_upload: state.open.large != 0,
        }
    }

    pub fn can_park(self, size: u64, pixels: u64) -> bool {
        !self.parked
            && self.active
            && self.draws
            && !self.failed
            && size >= 512 * 1024
            && pixels <= size / 4
            && !self.second_store
            && !self.copy
            && !self.large_cache
            && !self.large_upload
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Content {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) generation: u64,
}

#[repr(C)]
pub struct SyncHistory {
    entries: [Content; 64],
    next: u32,
}

impl SyncHistory {
    pub fn contains(&self, content: Content) -> bool {
        content.generation != 0 && content.handle != 0 && self.entries.contains(&content)
    }

    pub fn record(&mut self, content: Content, no_sync: bool, destination: u32) {
        if content.generation == 0
            || content.handle == 0
            || no_sync
            || content.handle == destination
        {
            return;
        }
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.handle == content.handle && e.va == content.va)
        {
            *entry = content;
        } else {
            let index = self.next as usize;
            self.entries[index] = content;
            self.next = ((index + 1) % self.entries.len()) as u32;
        }
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<SurfaceRef>() == 8 && align_of::<SurfaceRef>() == 4);
    assert!(offset_of!(SurfaceRef, handle) == 0 && offset_of!(SurfaceRef, surface_id) == 4);
    assert!(size_of::<Batch>() == 8 && align_of::<Batch>() == 1);
    assert!(offset_of!(Batch, parked) == 0 && offset_of!(Batch, active) == 1);
    assert!(offset_of!(Batch, draws) == 2 && offset_of!(Batch, failed) == 3);
    assert!(offset_of!(Batch, second_store) == 4 && offset_of!(Batch, copy) == 5);
    assert!(offset_of!(Batch, large_cache) == 6 && offset_of!(Batch, large_upload) == 7);
    assert!(size_of::<Content>() == 16 && align_of::<Content>() == 8);
    assert!(
        offset_of!(Content, handle) == 0
            && offset_of!(Content, va) == 4
            && offset_of!(Content, generation) == 8
    );
    assert!(size_of::<SyncHistory>() == 1032 && align_of::<SyncHistory>() == 8);
    assert!(offset_of!(SyncHistory, entries) == 0 && offset_of!(SyncHistory, next) == 1024);
};
