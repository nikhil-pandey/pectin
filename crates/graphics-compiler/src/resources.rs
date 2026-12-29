//! Render-pass pool choice and client buffer dependencies under the compiler lock.
#![forbid(unsafe_code)]

pub(crate) mod retirement;

use core::mem::{MaybeUninit, offset_of};

// Uploads use 256-byte slots. New buffers have a 256 KiB minimum and the
// backend rounds them to a 4 KiB page before allocating device memory.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Upload {
    allocate: u32,
    offset: u32,
    end: u32,
    accepted: bool,
}

const _: () = {
    assert!(size_of::<Upload>() == 16 && align_of::<Upload>() == 4);
    assert!(offset_of!(Upload, allocate) == 0 && offset_of!(Upload, offset) == 4);
    assert!(offset_of!(Upload, end) == 8 && offset_of!(Upload, accepted) == 12);
};

#[repr(C)]
pub(crate) struct Arena {
    count: u32,
    used: u32,
    capacity: u32,
}

const _: () = {
    assert!(size_of::<Arena>() == 12 && align_of::<Arena>() == 4);
    assert!(offset_of!(Arena, count) == 0 && offset_of!(Arena, used) == 4);
    assert!(offset_of!(Arena, capacity) == 8);
};

impl Arena {
    // Consult the locked pool only when the arena needs another mapped BO.
    pub(crate) fn plan(
        self,
        bytes: u32,
        pool: impl FnOnce() -> crate::shadow::BufferPool,
    ) -> Option<(Upload, u32)> {
        let plan = upload(self.count, self.used, self.capacity, bytes);
        if !plan.accepted {
            return None;
        }
        let best = if plan.allocate != 0 {
            pool().take(plan.allocate, true).unwrap_or(u32::MAX)
        } else {
            u32::MAX
        };
        Some((plan, best))
    }
}

fn upload(count: u32, used: u32, capacity: u32, bytes: u32) -> Upload {
    if bytes.checked_next_multiple_of(4096).is_none() {
        return Upload::default();
    }
    let size = bytes.next_multiple_of(256);
    if count != 0 && used <= capacity && size <= capacity - used {
        Upload {
            allocate: 0,
            offset: used,
            end: used + size,
            accepted: true,
        }
    } else if count < 64 {
        Upload {
            allocate: size.max(256 << 10),
            offset: 0,
            end: size,
            accepted: true,
        }
    } else {
        Upload::default()
    }
}

// Keep one pool available for encoding the next job. Applications can
// still have more passes open than they have submissions in flight.
pub(crate) fn in_flight_limit(window_server: bool) -> u32 {
    if window_server { 15 } else { 3 }
}

#[repr(C)]
pub(crate) struct PoolPlan {
    index: u32,
    binning: u32,
    indirect: u32,
    initialize: bool,
}

const _: () = {
    assert!(size_of::<PoolPlan>() == 16 && align_of::<PoolPlan>() == 4);
    assert!(offset_of!(PoolPlan, index) == 0 && offset_of!(PoolPlan, binning) == 4);
    assert!(offset_of!(PoolPlan, indirect) == 8 && offset_of!(PoolPlan, initialize) == 12);
};

#[repr(C)]
pub struct Pools {
    allocated: u16,
    compact: u16,
    busy: u16,
}

impl Pools {
    pub(crate) fn plan(self, compact: bool, window_server: bool) -> PoolPlan {
        let mut plan = PoolPlan {
            index: u32::MAX,
            binning: 0,
            indirect: 0,
            initialize: false,
        };
        if let Some(index) = self.pick(compact, in_flight_limit(window_server)) {
            let bit = 1 << index;
            plan.index = index;
            plan.initialize = self.allocated & bit == 0 || (self.compact & bit != 0) != compact;
            if plan.initialize && !compact {
                plan.binning = 1 << 20;
                plan.indirect = 8 << 20;
            }
        }
        plan
    }

    pub fn pick(&self, compact: bool, limit: u32) -> Option<u32> {
        let idle = self.allocated & !self.busy;
        let matched = idle & if compact { self.compact } else { !self.compact };
        if matched != 0 {
            return Some(matched.trailing_zeros());
        }
        // Keep room for the next pass. If resizing is necessary the last
        // idle pool is recycled, preserving the native scan order.
        let empty = !self.allocated & !self.busy;
        if empty != 0 && (idle == 0 || self.allocated.count_ones() <= limit) {
            return Some(empty.trailing_zeros());
        }
        if idle != 0 {
            return Some(15 - idle.leading_zeros());
        }
        None
    }
}

// Only the fields used by the render wrapper are visible here. The CPU
// mapping, name and other private mf_bo fields stay opaque.
#[repr(C, align(8))]
pub struct Binding {
    handle: u32,
    offset: u32,
    size: u32,
    mapping: [MaybeUninit<u8>; 12],
    no_sync: bool,
    no_post_sync: bool,
    client: u8,
    shared_read: bool,
    binning: bool,
    private: [MaybeUninit<u8>; 39],
    surface_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Access {
    pub(crate) handle: u32,
    offset: u32,
    surface_id: u32,
    shared_read: bool,
}

impl Access {
    pub fn conflicts(&self, bindings: &[Binding]) -> bool {
        bindings.iter().any(|prior| {
            let alias = self.surface_id != 0 && self.surface_id == prior.surface_id;
            let both_read = self.surface_id == 0
                && self.shared_read
                && prior.shared_read
                && self.offset != 0
                && prior.offset == self.offset;
            (alias || self.handle == prior.handle) && !both_read
        })
    }

    pub fn merge(
        &self,
        bindings: &mut [Binding],
        size: u32,
        no_sync: bool,
        no_post_sync: bool,
    ) -> Option<u32> {
        // Several allocations in a heap can share a handle. Any writable
        // or unclassified binding wins regardless of discovery order.
        let (index, bo) = bindings
            .iter_mut()
            .enumerate()
            .find(|(_, bo)| bo.handle == self.handle && bo.offset == self.offset)?;
        bo.shared_read &= self.shared_read;
        bo.no_sync &= no_sync;
        bo.no_post_sync &= no_post_sync;
        if size != 0 && size != u32::MAX && (bo.size == u32::MAX || size > bo.size) {
            bo.size = size;
        }
        Some(index as u32)
    }
}

const _: () = {
    assert!(size_of::<Pools>() == 6 && align_of::<Pools>() == 2);
    assert!(offset_of!(Pools, allocated) == 0 && offset_of!(Pools, compact) == 2);
    assert!(offset_of!(Pools, busy) == 4);
    assert!(size_of::<Binding>() == 72 && align_of::<Binding>() == 8);
    assert!(offset_of!(Binding, handle) == 0 && offset_of!(Binding, offset) == 4);
    assert!(offset_of!(Binding, size) == 8 && offset_of!(Binding, no_sync) == 24);
    assert!(offset_of!(Binding, no_post_sync) == 25 && offset_of!(Binding, shared_read) == 27);
    assert!(offset_of!(Binding, binning) == 28 && offset_of!(Binding, surface_id) == 68);
    assert!(size_of::<Access>() == 16 && align_of::<Access>() == 4);
    assert!(offset_of!(Access, handle) == 0 && offset_of!(Access, offset) == 4);
    assert!(offset_of!(Access, surface_id) == 8 && offset_of!(Access, shared_read) == 12);
};

/// A render job retains one wrapper for each (handle, GPU address) pair.
/// A zero byte span means that the allocation's size is unknown.
pub(crate) struct Client {
    pub(crate) access: Access,
    pub(crate) size: u32,
    pub(crate) no_sync: bool,
    pub(crate) no_post_sync: bool,
}

impl Client {
    pub(crate) fn new(
        handle: u32,
        offset: u32,
        size: u32,
        no_sync: bool,
        no_post_sync: bool,
        shared_read: bool,
    ) -> Self {
        Self {
            access: Access {
                handle,
                offset,
                surface_id: 0,
                shared_read,
            },
            size,
            no_sync,
            no_post_sync,
        }
    }

    pub(crate) fn buffer(&self) -> pectin_graphics_layout::transfer::Buffer {
        use pectin_graphics_layout::transfer::Buffer;
        Buffer {
            handle: self.access.handle,
            offset: self.access.offset,
            size: if self.size == 0 { u32::MAX } else { self.size },
            no_sync: self.no_sync,
            no_post_sync: self.no_post_sync,
            client_mapped: self.access.handle != 0,
            shared_read: self.access.shared_read,
            ..Buffer::default()
        }
    }
}

// Shadow copies and renders both need a completion ticket and a backend
// that supports queued work. A render also checks the job shape below.
pub(crate) fn pass_queues(ticket: bool, queued_compute: bool) -> bool {
    ticket && queued_compute
}

pub(crate) fn can_share(surface: bool, callback: bool, writes_memory: bool, failed: bool) -> bool {
    surface && callback && !writes_memory && !failed
}

// Preserve wrapper order, including distinct bindings of the same handle.
// Only a proven shared read can skip writer tracking.
impl Binding {
    pub(crate) fn write_handle(&self) -> Option<u32> {
        (!self.shared_read).then_some(self.handle)
    }
}

// Only a single, non-layered color pass can be queued or report partial
// damage. The latter additionally needs an exact load/store view.
#[repr(C)]
pub(crate) struct Job {
    pub(crate) targets: u32,
    pub(crate) samples: u32,
    pub(crate) layers: u32,
    pub(crate) jobs: u32,
    pub(crate) depth_stencil: bool,
}

impl Job {
    fn single(&self) -> bool {
        self.targets == 1
            && self.samples == 1
            && self.layers == 1
            && self.jobs == 1
            && !self.depth_stencil
    }

    pub(crate) fn queues(
        &self,
        queued: bool,
        tracked: bool,
        sid: u32,
        handle: u32,
        target_sid: u32,
        target_handle: u32,
    ) -> bool {
        queued
            && self.single()
            && (!tracked || (sid != 0 && sid == target_sid && handle == target_handle))
    }
}

#[repr(C)]
pub(crate) struct Store {
    job: Job,
    handle: u32,
    offset: u32,
    stride: u32,
    width: u32,
    height: u32,
    pass_width: u32,
    pass_height: u32,
    output_handle: u32,
    output_pitch: u32,
    output_width: u32,
    output_height: u32,
    store: bool,
    load: bool,
    resolve: bool,
    raster: bool,
}

impl Store {
    pub(crate) fn partial(&self) -> bool {
        self.job.single()
            && self.store
            && self.load
            && !self.resolve
            && self.raster
            && self.handle == self.output_handle
            && self.offset == 0
            && self.stride == self.output_pitch
            && self.width == self.output_width
            && self.height == self.output_height
            && self.pass_width == self.output_width
            && self.pass_height == self.output_height
    }
}

#[repr(u8)]
pub(crate) enum Step {
    FlushEarlier,
    WaitInputs,
    Mark,
    Invalidate,
    CanQueue,
    MakeRoom,
    Join,
    TrackShared,
    SubmitAsync,
    SubmitSync,
    FinishCopies,
}

pub(crate) fn submit(share: bool, mut perform: impl FnMut(Step) -> bool) -> bool {
    use Step::*;
    if share {
        if !perform(CanQueue) || !perform(WaitInputs) {
            return false;
        }
        perform(MakeRoom);
        if !perform(Join) {
            return false;
        }
        perform(Mark);
        perform(TrackShared);
        return true;
    }

    perform(FlushEarlier);
    if !perform(WaitInputs) {
        return false;
    }
    perform(Mark);
    if perform(CanQueue) {
        perform(MakeRoom);
        if !perform(SubmitAsync) {
            perform(Invalidate);
            return false;
        }
        return true;
    }
    // Complete queued texture copies even if submission itself failed.
    let submitted = perform(SubmitSync);
    let copied = perform(FinishCopies);
    let ok = submitted && copied;
    perform(if ok { Mark } else { Invalidate });
    ok
}

const _: () = {
    assert!(size_of::<Job>() == 20 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, targets) == 0 && offset_of!(Job, samples) == 4);
    assert!(
        offset_of!(Job, layers) == 8
            && offset_of!(Job, jobs) == 12
            && offset_of!(Job, depth_stencil) == 16
    );
    assert!(size_of::<Store>() == 68 && align_of::<Store>() == 4);
    assert!(offset_of!(Store, job) == 0);
    assert!(offset_of!(Store, handle) == 20);
    assert!(offset_of!(Store, offset) == 24);
    assert!(offset_of!(Store, stride) == 28);
    assert!(offset_of!(Store, width) == 32);
    assert!(offset_of!(Store, height) == 36);
    assert!(offset_of!(Store, pass_width) == 40);
    assert!(offset_of!(Store, pass_height) == 44);
    assert!(offset_of!(Store, output_handle) == 48);
    assert!(offset_of!(Store, output_pitch) == 52);
    assert!(offset_of!(Store, output_width) == 56);
    assert!(offset_of!(Store, output_height) == 60);
    assert!(offset_of!(Store, store) == 64);
    assert!(offset_of!(Store, load) == 65);
    assert!(offset_of!(Store, resolve) == 66);
    assert!(offset_of!(Store, raster) == 67);
    assert!(Step::FlushEarlier as u8 == 0);
    assert!(Step::WaitInputs as u8 == 1);
    assert!(Step::Mark as u8 == 2);
    assert!(Step::Invalidate as u8 == 3);
    assert!(Step::CanQueue as u8 == 4);
    assert!(Step::MakeRoom as u8 == 5);
    assert!(Step::Join as u8 == 6);
    assert!(Step::TrackShared as u8 == 7);
    assert!(Step::SubmitAsync as u8 == 8);
    assert!(Step::SubmitSync as u8 == 9);
    assert!(Step::FinishCopies as u8 == 10);
};

// A split needs storage for transient depth and stencil. Keep the original
// per-aspect reservation even though packed D24S8 uses only one surface.
#[repr(C)]
pub(crate) struct Capacity {
    pub(crate) buffers: u32,
    pub(crate) shadows: u32,
    pub(crate) transient_depth: bool,
    pub(crate) transient_stencil: bool,
}

#[repr(C)]
pub(crate) struct DrawRoom {
    pub(crate) indirect: u32,
    pub(crate) resources_full: bool,
}

impl Capacity {
    pub(crate) fn room(self, layers: u32) -> DrawRoom {
        let budget = 64 - u32::from(self.transient_depth) - u32::from(self.transient_stencil);
        // Reserve space for each layer's generic tile list at job end.
        let lists = if layers > 1 {
            layers.wrapping_mul(256)
        } else {
            0
        };
        DrawRoom {
            indirect: 65536u32.wrapping_add(lists),
            resources_full: self.buffers > budget || self.shadows > 32,
        }
    }
}

impl Job {
    pub(crate) fn can_bound(&self, draws: u32, width: u32, height: u32, bbox_only: bool) -> bool {
        self.single() && bbox_only && (1..=64).contains(&draws) && width <= 8192 && height <= 8192
    }

    pub(crate) fn compact(&self, window_server: bool, disabled: bool) -> bool {
        window_server
            || (!disabled
                && self.targets == 1
                && self.samples <= 1
                && self.layers <= 1
                && !self.depth_stencil)
    }

    pub(crate) fn keep_mip(&self, root: bool, failed: bool, resolve: bool) -> bool {
        root && !failed && self.single() && !resolve
    }
}

// WindowServer's known transform reads one matrix and 48-byte vertices.
// Only triangle lists and strips with a full-surface viewport use this path.
const FIXED_STRIDE: u32 = 48;

#[repr(C)]
pub(crate) struct BoundDraw {
    pub(crate) viewport: [f32; 4],
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) vertices: u32,
    pub(crate) stride: u32,
    pub(crate) instances: u32,
    pub(crate) primitive: u8,
    pub(crate) index_type: u8,
    pub(crate) offset: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct FixedLayout {
    vertex_bytes: u32,
    index_bytes: u8,
    strip: bool,
    pub(crate) valid: bool,
}

impl BoundDraw {
    pub(crate) fn fixed(&self) -> bool {
        matches!(self.primitive, 3 | 4)
            && !self.offset
            && self.instances == 1
            && (3..=192).contains(&self.vertices)
            && self.index_type <= 1
            && self.stride == FIXED_STRIDE
            && self.viewport == [0.0, 0.0, self.width as f32, self.height as f32]
    }

    pub(crate) fn layout(
        &self,
        indexed: bool,
        has_matrix: bool,
        zero_matrix: bool,
        matrix_upload: impl FnOnce() -> Option<u32>,
        vertex_bytes: impl FnOnce() -> u32,
    ) -> FixedLayout {
        // Retained buffers are checked when mapped. For setBytes even an
        // empty upload must be distinguished from a retained buffer.
        if !self.fixed()
            || !has_matrix
            || zero_matrix
            || matrix_upload().is_some_and(|n| n < size_of::<crate::render::Transform>() as u32)
        {
            return FixedLayout::default();
        }
        FixedLayout {
            vertex_bytes: vertex_bytes(),
            index_bytes: match (indexed, self.index_type) {
                (false, _) => 0,
                (true, 0) => 2,
                (true, _) => 4,
            },
            strip: self.primitive == 4,
            valid: true,
        }
    }
}

// Reject restart indices and require just the position, since the remaining
// attributes of a referenced vertex can be unwritten.
pub(crate) fn position_offset(index: u32, index_bytes: u32, vertex_bytes: u32) -> Option<u32> {
    if (index_bytes == 2 && index == u32::from(u16::MAX)) || index == u32::MAX {
        return None;
    }
    let offset = index.checked_mul(FIXED_STRIDE)?;
    let end = offset.checked_add(size_of::<crate::render::Position>() as u32)?;
    (end <= vertex_bytes).then_some(offset)
}

// A full-surface scissor offers no tighter bound than the pass itself.
pub(crate) fn partial_clip(width: u32, height: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> bool {
    x0 < x1 && y0 < y1 && x1 <= width && y1 <= height && (x0, y0, x1, y1) != (0, 0, width, height)
}

const _: () = {
    assert!(size_of::<BoundDraw>() == 40 && align_of::<BoundDraw>() == 4);
    assert!(offset_of!(BoundDraw, viewport) == 0 && offset_of!(BoundDraw, width) == 16);
    assert!(offset_of!(BoundDraw, height) == 20 && offset_of!(BoundDraw, vertices) == 24);
    assert!(offset_of!(BoundDraw, stride) == 28 && offset_of!(BoundDraw, instances) == 32);
    assert!(offset_of!(BoundDraw, primitive) == 36 && offset_of!(BoundDraw, index_type) == 37);
    assert!(offset_of!(BoundDraw, offset) == 38);
    assert!(size_of::<FixedLayout>() == 8 && align_of::<FixedLayout>() == 4);
    assert!(
        offset_of!(FixedLayout, vertex_bytes) == 0 && offset_of!(FixedLayout, index_bytes) == 4
    );
    assert!(offset_of!(FixedLayout, strip) == 5 && offset_of!(FixedLayout, valid) == 6);
};

pub(crate) fn split_aspects(depth: bool, stencil: bool, packed: bool) -> u8 {
    u8::from(depth) | (u8::from(stencil && !(depth && packed)) << 1)
}

pub(crate) fn invalidate_aspects(store: u8, scratch: u8, same: bool) -> u8 {
    // A combined depth/stencil surface needs one invalidation.
    let unique = if same && store & 1 != 0 { 1 } else { 3 };
    store & !scratch & unique
}

const _: () = {
    assert!(size_of::<Capacity>() == 12 && align_of::<Capacity>() == 4);
    assert!(offset_of!(Capacity, buffers) == 0 && offset_of!(Capacity, shadows) == 4);
    assert!(
        offset_of!(Capacity, transient_depth) == 8 && offset_of!(Capacity, transient_stencil) == 9
    );
    assert!(size_of::<DrawRoom>() == 8 && align_of::<DrawRoom>() == 4);
    assert!(offset_of!(DrawRoom, indirect) == 0 && offset_of!(DrawRoom, resources_full) == 4);
};

// The compiler lock spans the entire sequence. Native code owns the pass,
// its command list and all GPU resources, including any deferred cleanup.
#[repr(u8)]
pub(crate) enum FinishStep {
    PreserveTargets,
    Drain,
    PrepareMirrors,
    CopyShadows,
    TryShare,
    Encode,
    Submit,
    Visibility,
    RecordSplit,
    InvalidateColors,
    InvalidateDepthStencil,
    ReleaseShadows,
    Restart,
    PublishTime,
    CacheColors,
    RecordFinal,
    RecordFailure,
}

pub(crate) fn split(prepare: bool, mut perform: impl FnMut(FinishStep) -> bool) -> bool {
    use FinishStep::*;
    if !perform(PreserveTargets) {
        return false;
    }
    // A capacity split can precede endEncoding. Drain before uploading
    // host mirrors, since a mirror may itself be the source of a TFU copy.
    if prepare {
        perform(Drain);
        perform(PrepareMirrors);
    }
    if !perform(CopyShadows) || !perform(Encode) || !perform(Submit) {
        return false;
    }
    perform(RecordSplit);
    // Intermediate jobs store even targets discarded at the end of the pass.
    perform(InvalidateColors);
    perform(InvalidateDepthStencil);
    perform(ReleaseShadows);
    perform(Restart)
}

pub(crate) fn finish(mip: bool, mut perform: impl FnMut(FinishStep) -> bool) -> bool {
    use FinishStep::*;
    if !perform(CopyShadows) {
        return false;
    }
    let shared = !mip && perform(TryShare);
    let submitted = shared || (perform(Encode) && perform(Submit));
    let ok = submitted && perform(Visibility);
    if ok {
        perform(InvalidateDepthStencil);
        perform(PublishTime);
        perform(CacheColors);
    }
    // Timing starts after the copies and includes a failed final job.
    perform(if ok { RecordFinal } else { RecordFailure });
    ok
}

const _: () = {
    assert!(FinishStep::PreserveTargets as u8 == 0);
    assert!(FinishStep::Drain as u8 == 1);
    assert!(FinishStep::PrepareMirrors as u8 == 2);
    assert!(FinishStep::CopyShadows as u8 == 3);
    assert!(FinishStep::TryShare as u8 == 4);
    assert!(FinishStep::Encode as u8 == 5);
    assert!(FinishStep::Submit as u8 == 6);
    assert!(FinishStep::Visibility as u8 == 7);
    assert!(FinishStep::RecordSplit as u8 == 8);
    assert!(FinishStep::InvalidateColors as u8 == 9);
    assert!(FinishStep::InvalidateDepthStencil as u8 == 10);
    assert!(FinishStep::ReleaseShadows as u8 == 11);
    assert!(FinishStep::Restart as u8 == 12);
    assert!(FinishStep::PublishTime as u8 == 13);
    assert!(FinishStep::CacheColors as u8 == 14);
    assert!(FinishStep::RecordFinal as u8 == 15);
    assert!(FinishStep::RecordFailure as u8 == 16);
};

#[repr(u8)]
pub(crate) enum Barrier {
    Failed,
    Empty,
    Split,
    Rejected,
}

// Only work issued since the previous barrier needs to become visible.
pub(crate) fn barrier(
    failed: bool,
    draws: u32,
    prepare: bool,
    perform: impl FnMut(FinishStep) -> bool,
) -> Barrier {
    if failed {
        Barrier::Failed
    } else if draws == 0 {
        Barrier::Empty
    } else if split(prepare, perform) {
        Barrier::Split
    } else {
        Barrier::Rejected
    }
}
