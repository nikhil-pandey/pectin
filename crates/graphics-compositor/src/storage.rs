//! Surface wrappers and the backing storage for sampled textures. All GPU
//! handles here are borrowed. Only the native allocator maps or releases them.
#![forbid(unsafe_code)]

use crate::batch::{Content, SyncHistory};
use crate::compositor::{BGR10A2, Image, RG16U, RGBA8, RGBA16F, XR10, XR10_1P, XR10_2P};
use crate::rings::{self, Usage};
use crate::submission::SLOTS;
use core::ffi::{CStr, c_void};
use core::ptr::NonNull;

const FOREIGN: usize = 40;
const LARGE_BUFFERS: usize = 8;
pub(crate) type Handle = Option<NonNull<c_void>>;

// These native mf_bo wrappers live inside the batch. Recorded draws retain
// their addresses, so update an existing entry in place and never reorder it.
#[repr(C)]
#[derive(Clone, Default)]
pub struct Buffer {
    pub(crate) handle: u32,
    offset: u32,
    pub(crate) size: u32,
    pub(crate) map: Handle,
    pub(crate) no_sync: bool,
    pub(crate) no_post_sync: bool,
    client_mapped: bool,
    shared_read: bool,
    binning: bool,
    pub(crate) upload_bytes: u32,
    name: [u8; 32],
    pub(crate) surface_id: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Client {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) size: u32,
    pub(crate) surface_id: u32,
    pub(crate) generation: u64,
    pub(crate) clean: bool,
    pub(crate) no_post_sync: bool,
}

impl Client {
    fn buffer(&self, name: &[u8], twin: bool) -> Buffer {
        let mut buffer = Buffer {
            handle: self.handle,
            offset: self.va,
            size: self.size,
            no_sync: self.clean,
            no_post_sync: self.no_post_sync,
            client_mapped: twin || self.handle != 0,
            surface_id: self.surface_id,
            ..Buffer::default()
        };
        buffer.name[..name.len()].copy_from_slice(name);
        buffer
    }

    pub fn target(&self, twin: bool) -> Buffer {
        self.buffer(if twin { b"ws_bgra" } else { b"ws_target" }, twin)
    }
}

#[repr(C)]
pub struct Raster {
    pub(crate) format: u32,
    pub(crate) alpha_offset: u32,
    pub(crate) separate_alpha: bool,
    pub(crate) twin: bool,
}

pub fn raster(format: i32, offset: u32, alpha: u32) -> Raster {
    // mfv3d.h raster formats. Packed XR and RG16U use one integer per pixel.
    let native = match format {
        RGBA8 => 1,
        XR10 | XR10_1P | XR10_2P | RG16U => 2,
        RGBA16F => 3,
        BGR10A2 => 20,
        _ => 0,
    };
    Raster {
        format: native,
        alpha_offset: offset.wrapping_add(alpha),
        separate_alpha: format == XR10_2P,
        twin: format == RGBA16F,
    }
}

#[repr(C)]
pub struct Foreign {
    pub(crate) buffers: [Buffer; FOREIGN],
    generations: [u64; FOREIGN],
    count: u32,
}

impl Foreign {
    // Count all wrappers, but only charge known source sizes. Truncate to
    // KiB per BO as in the native job trace, before adding the sizes.
    pub(crate) fn trace(&self, target: u32) -> (u32, u32) {
        let kib = self
            .buffers
            .iter()
            .take(self.count as usize)
            .filter(|bo| bo.handle != target && bo.size != u32::MAX)
            .map(|bo| bo.size / 1024)
            .sum();
        (self.count, kib)
    }

    pub fn sample(&mut self, client: Client) -> Option<u32> {
        let count = self.count as usize;
        for (i, bo) in self.buffers.get_mut(..count)?.iter_mut().enumerate() {
            if bo.handle != client.handle || bo.offset != client.va {
                continue;
            }
            bo.size = bo.size.max(client.size);
            bo.no_sync &= client.clean;
            // Mixed generations in the same job cannot establish a clean copy.
            if self.generations[i] != client.generation {
                self.generations[i] = 0;
            }
            return Some(i as u32);
        }
        let mut buffer = client.buffer(b"ws_tex", false);
        buffer.no_post_sync = true;
        *self.buffers.get_mut(count)? = buffer;
        self.generations[count] = client.generation;
        self.count += 1;
        Some(count as u32)
    }

    pub fn record(&self, sync: &mut SyncHistory, target: u32) {
        for (i, bo) in self.buffers.iter().take(self.count as usize).enumerate() {
            sync.record(
                Content {
                    handle: bo.handle,
                    va: bo.offset,
                    generation: self.generations[i],
                },
                bo.no_sync,
                target,
            );
        }
    }
}

// Old client addresses are identities only. Row comparisons always use the
// current client's pointers, even when the same address has been recycled.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Source {
    pub(crate) image: Image,
    pub(crate) pitch: u32,
    pub(crate) alpha_pitch: u32,
    pub(crate) cpu: usize,
    pub(crate) alpha_cpu: usize,
}

impl Source {
    fn matches(&self, other: &Self) -> bool {
        self.cpu == other.cpu
            && self.image.fmt == other.image.fmt
            && self.image.width == other.image.width
            && self.image.height == other.image.height
            && self.pitch == other.pitch
            && (!self.image.two_planes()
                || (self.alpha_cpu == other.alpha_cpu
                    && self.alpha_pitch == other.alpha_pitch
                    && self.image.second_bytes() == other.image.second_bytes()
                    && self.image.second_rows() == other.image.second_rows()))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Binding {
    pub(crate) buffer: Handle,
    pub(crate) offset: u32,
    pub(crate) pitch: u32,
    pub(crate) alpha_offset: u32,
    pub(crate) alpha_pitch: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Snapshot {
    pub(crate) source: Source,
    pub(crate) binding: Binding,
}

// Only the newest matching entry is compared. If its texels differ, the
// allocation has changed and older snapshots are not considered.
pub fn find(entries: &[Snapshot], source: &Source) -> Option<usize> {
    entries
        .iter()
        .rposition(|entry| entry.binding.buffer.is_some() && entry.source.matches(source))
}

#[repr(C)]
#[derive(Default)]
pub struct Stage {
    pub(crate) kind: u32,
    pub(crate) bytes: u32,
    pub(crate) pitch: u32,
    pub(crate) alpha_offset: u32,
    pub(crate) alpha_pitch: u32,
}

pub(crate) const RING: u32 = 1;
pub(crate) const CACHE: u32 = 2;
pub(crate) const CONFLICT: u32 = 3;

pub fn stage(image: Image, have_big: bool) -> Stage {
    let Some(layout) = image.layout().filter(|l| l.size != 0) else {
        return Stage::default();
    };
    let kind = if layout.size <= u64::from(rings::LARGE) {
        RING
    } else if have_big {
        CONFLICT
    } else {
        CACHE
    };
    Stage {
        kind,
        bytes: layout.size as u32,
        pitch: layout.pitch,
        alpha_offset: layout.offset,
        alpha_pitch: layout.second_pitch,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Storage {
    pool: u32,
    pub(crate) offset: u32,
    allocate: u32,
}

impl Storage {
    pub(crate) fn large(&self) -> bool {
        self.pool == LARGE
    }

    pub(crate) fn cache(&self) -> bool {
        self.pool == BIG
    }
}

const COMPACT: u32 = 1;
const SMALL: u32 = 2;
const LARGE: u32 = 3;
const BIG: u32 = 4;

impl Stage {
    pub fn place(&self, usage: Usage, pack_small: bool, capacity: u32) -> Storage {
        if self.kind == CACHE {
            let size = rings::cache_capacity(u64::from(self.bytes));
            return Storage {
                pool: if size == 0 { 0 } else { BIG },
                offset: 0,
                allocate: if self.bytes > capacity { size } else { 0 },
            };
        }
        let place = usage.placement(self.bytes, pack_small);
        if self.kind != RING || !place.valid {
            return Storage::default();
        }
        let pool = if place.compact {
            COMPACT
        } else if place.large {
            LARGE
        } else {
            SMALL
        };
        Storage {
            pool,
            offset: place.offset,
            allocate: 0,
        }
    }
}

// Each of the eight large upload buffers can be referenced by a submission
// slot. A slot may have been rebound since a buffer last passed through it.
#[repr(C)]
pub struct LargePool {
    buffers: [Handle; LARGE_BUFFERS],
    slots: [Handle; SLOTS as usize],
    owners: [u32; LARGE_BUFFERS],
    next: u32,
}

impl LargePool {
    pub fn wait_for(&self) -> Option<u32> {
        let i = self.next as usize;
        let bo = self.buffers[i]?;
        let owner = self.owners[i];
        (self.slots[owner as usize] == Some(bo)).then_some(owner)
    }

    pub fn bind(&mut self, slot: u32) {
        if let Some(owner) = self.wait_for() {
            self.slots[owner as usize] = None;
        }
        let i = self.next as usize;
        self.owners[i] = slot;
        self.slots[slot as usize] = self.buffers[i];
        self.next = ((i + 1) % LARGE_BUFFERS) as u32;
    }
}

// Small buffers belong to one submission slot. The large ring and the
// persistent picture cache are shared. Only the cache is replaced in place.
#[repr(C)]
pub struct UploadPool {
    large: LargePool,
    small: [Handle; SLOTS as usize],
    attempted: [bool; SLOTS as usize],
    cache: Handle,
    pub(crate) capacity: u32,
    compact: [Handle; SLOTS as usize],
}

pub struct UploadSlot {
    pub index: u32,
    pub using_large: bool,
}

impl UploadPool {
    // mf_bo_wrote in mfv3d.h skips missing buffers. A present buffer
    // with no new bytes still needs a nonzero marker because zero requests
    // synchronization of the whole allocation.
    pub(crate) fn writes(
        &self,
        slot: usize,
        streams: StreamBuffers,
        recording: &crate::recording::Recording,
    ) -> impl Iterator<Item = (NonNull<c_void>, u32)> {
        let (vertices, params) = recording.progress.stream_bytes();
        let usage = Usage::new((vertices, params), recording.small, recording.large);
        [
            (streams.compact, usage.compact_used()),
            (streams.vertex, vertices),
            (streams.params, params),
            (self.small[slot], recording.small),
            (self.large.slots[slot], recording.large),
        ]
        .into_iter()
        .filter_map(|(buffer, bytes)| Some((buffer?, bytes.max(1))))
    }

    pub fn acquire(
        &mut self,
        plan: Storage,
        slot: UploadSlot,
        wait: impl FnOnce(i32),
        create: impl FnOnce(u32, &CStr, &CStr, bool) -> Handle,
        destroy: impl FnOnce(NonNull<c_void>),
    ) -> Handle {
        let i = slot.index as usize;
        match plan.pool {
            COMPACT => self.compact[i],
            SMALL => {
                // A small-buffer allocation is attempted at most once per slot,
                // including on failure. Large allocations can be retried.
                if !self.attempted[i] {
                    self.attempted[i] = true;
                    self.small[i] = create(rings::SMALL, c"mfws_upload_sm", c"small upload", false);
                }
                self.small[i]
            }
            LARGE if slot.using_large => self.large.slots[i],
            LARGE => {
                if let Some(owner) = self.large.wait_for() {
                    wait(owner as i32);
                }
                let next = self.large.next as usize;
                if self.large.buffers[next].is_none() {
                    self.large.buffers[next] =
                        create(rings::LARGE, c"mfws_upload_lg", c"large upload", false);
                }
                let buffer = self.large.buffers[next]?;
                self.large.bind(slot.index);
                Some(buffer)
            }
            BIG => {
                if plan.allocate != 0 {
                    // Admission drained any cache readers and staging cleared
                    // the snapshot. A failed replacement leaves no capacity.
                    if let Some(old) = self.cache.take() {
                        destroy(old);
                    }
                    self.capacity = 0;
                    self.cache = create(plan.allocate, c"mfws_big_cache", c"big cache", true);
                    if self.cache.is_some() {
                        self.capacity = plan.allocate;
                    }
                }
                self.cache
            }
            _ => None,
        }
    }
}

pub fn drain_cache(miss: bool, active: bool, readers: &[bool; SLOTS as usize]) -> bool {
    miss && (active || readers.contains(&true))
}

// Native sub_slot owns its pool and mapped buffers through GPU completion.
// The first member has the exact layout of V3D's private mf_job_pool.
#[cfg(not(feature = "comparison"))]
#[repr(C)]
pub(crate) struct SubmissionSlot {
    pub(crate) pool: crate::v3d::PoolStorage,
    pub(crate) blur: Option<NonNull<Buffer>>,
    pub(crate) vertex: Handle,
    pub(crate) params: Handle,
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<SubmissionSlot>() == 80 && align_of::<SubmissionSlot>() == 8);
    assert!(offset_of!(SubmissionSlot, pool) == 0 && offset_of!(SubmissionSlot, blur) == 56);
    assert!(offset_of!(SubmissionSlot, vertex) == 64 && offset_of!(SubmissionSlot, params) == 72);
};

#[repr(C)]
#[derive(Default)]
pub struct StreamBuffers {
    pub(crate) compact: Handle,
    pub(crate) vertex: Handle,
    pub(crate) params: Handle,
}

#[repr(C)]
#[derive(Default)]
pub struct Selected {
    pub(crate) vertex: Handle,
    pub(crate) params: Handle,
    pub(crate) param_offset: u32,
}

impl StreamBuffers {
    pub fn select(&self, used: Usage, vertices: u32, params: u32) -> Selected {
        let streams = used.streams(vertices, params);
        Selected {
            vertex: if streams.vertex_compact {
                self.compact
            } else {
                self.vertex
            },
            params: if streams.params_compact {
                self.compact
            } else {
                self.params
            },
            param_offset: streams.param_offset,
        }
    }

    pub fn fits(&self, job: &[Handle], used: Usage, vertices: u32, params: u32) -> bool {
        const LIMIT: usize = 64;
        // Three shader programs and two sources, plus up to two stream
        // buffers when vertex and parameter data leave the shared page.
        if job.len() + 7 <= LIMIT {
            return true;
        }
        let streams = self.select(used, vertices, params);
        let add_vertex = !job.contains(&streams.vertex);
        let add_params = streams.params != streams.vertex && !job.contains(&streams.params);
        job.len() + 5 + usize::from(add_vertex) + usize::from(add_params) <= LIMIT
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Selected>() == 24 && align_of::<Selected>() == 8);
    assert!(offset_of!(Selected, vertex) == 0);
    assert!(offset_of!(Selected, params) == 8);
    assert!(offset_of!(Selected, param_offset) == 16);
    assert!(size_of::<StreamBuffers>() == 24 && align_of::<StreamBuffers>() == 8);
    assert!(offset_of!(StreamBuffers, compact) == 0);
    assert!(offset_of!(StreamBuffers, vertex) == 8);
    assert!(offset_of!(StreamBuffers, params) == 16);
    assert!(size_of::<Buffer>() == 72 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, offset) == 4);
    assert!(offset_of!(Buffer, size) == 8);
    assert!(offset_of!(Buffer, map) == 16);
    assert!(offset_of!(Buffer, no_sync) == 24);
    assert!(offset_of!(Buffer, no_post_sync) == 25);
    assert!(offset_of!(Buffer, client_mapped) == 26);
    assert!(offset_of!(Buffer, shared_read) == 27);
    assert!(offset_of!(Buffer, binning) == 28);
    assert!(offset_of!(Buffer, upload_bytes) == 32);
    assert!(offset_of!(Buffer, name) == 36);
    assert!(offset_of!(Buffer, surface_id) == 68);
    assert!(size_of::<Client>() == 32 && align_of::<Client>() == 8);
    assert!(offset_of!(Client, handle) == 0);
    assert!(offset_of!(Client, va) == 4);
    assert!(offset_of!(Client, size) == 8);
    assert!(offset_of!(Client, surface_id) == 12);
    assert!(offset_of!(Client, generation) == 16);
    assert!(offset_of!(Client, clean) == 24);
    assert!(offset_of!(Client, no_post_sync) == 25);
    assert!(size_of::<Raster>() == 12 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, format) == 0);
    assert!(offset_of!(Raster, alpha_offset) == 4);
    assert!(offset_of!(Raster, separate_alpha) == 8);
    assert!(offset_of!(Raster, twin) == 9);
    assert!(size_of::<Foreign>() == 3208 && align_of::<Foreign>() == 8);
    assert!(offset_of!(Foreign, buffers) == 0);
    assert!(offset_of!(Foreign, generations) == 2880);
    assert!(offset_of!(Foreign, count) == 3200);
    assert!(size_of::<Source>() == 48 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, image) == 0);
    assert!(offset_of!(Source, pitch) == 20);
    assert!(offset_of!(Source, alpha_pitch) == 24);
    assert!(offset_of!(Source, cpu) == 32);
    assert!(offset_of!(Source, alpha_cpu) == 40);
    assert!(size_of::<Binding>() == 24 && align_of::<Binding>() == 8);
    assert!(offset_of!(Binding, buffer) == 0);
    assert!(offset_of!(Binding, offset) == 8);
    assert!(offset_of!(Binding, pitch) == 12);
    assert!(offset_of!(Binding, alpha_offset) == 16);
    assert!(offset_of!(Binding, alpha_pitch) == 20);
    assert!(size_of::<Snapshot>() == 72 && align_of::<Snapshot>() == 8);
    assert!(offset_of!(Snapshot, source) == 0);
    assert!(offset_of!(Snapshot, binding) == 48);
    assert!(size_of::<Stage>() == 20 && align_of::<Stage>() == 4);
    assert!(offset_of!(Stage, kind) == 0);
    assert!(offset_of!(Stage, bytes) == 4);
    assert!(offset_of!(Stage, pitch) == 8);
    assert!(offset_of!(Stage, alpha_offset) == 12);
    assert!(offset_of!(Stage, alpha_pitch) == 16);
    assert!(size_of::<Storage>() == 12 && align_of::<Storage>() == 4);
    assert!(offset_of!(Storage, pool) == 0);
    assert!(offset_of!(Storage, offset) == 4);
    assert!(offset_of!(Storage, allocate) == 8);
    assert!(size_of::<LargePool>() == 296 && align_of::<LargePool>() == 8);
    assert!(offset_of!(LargePool, buffers) == 0);
    assert!(offset_of!(LargePool, slots) == 64);
    assert!(offset_of!(LargePool, owners) == 256);
    assert!(offset_of!(LargePool, next) == 288);
    assert!(size_of::<UploadPool>() == 720 && align_of::<UploadPool>() == 8);
    assert!(offset_of!(UploadPool, large) == 0 && offset_of!(UploadPool, small) == 296);
    assert!(offset_of!(UploadPool, attempted) == 488 && offset_of!(UploadPool, cache) == 512);
    assert!(offset_of!(UploadPool, capacity) == 520 && offset_of!(UploadPool, compact) == 528);
};
