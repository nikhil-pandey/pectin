//! Validated textures and admission into the current WindowServer job.
//! A reservation is advisory until any submission and clear replay finish.
#![forbid(unsafe_code)]

pub mod render;

use crate::batch::{Content, SurfaceRef, SyncHistory};
use crate::draw_plan::{Action, Inputs, Sample};
use crate::order::{self, Jobs};
use crate::recording::MAX_UPLOADS;
use crate::rings::Usage;
use crate::runtime;
use crate::storage::{self, Binding, Client, Handle, Snapshot, Source, Storage, UploadSlot};
use crate::submission::SLOTS;
use crate::validation::Surface;
use core::ffi::CStr;

#[repr(C)]
pub struct Stages {
    pub(crate) op: i32,
    pub(crate) inputs: [i32; 2],
    pub(crate) count: i32,
    pub(crate) used: [bool; 2],
    pub(crate) formats: [i32; 2],
}

impl Stages {
    pub(crate) fn resolve(
        inputs: crate::stage::Inputs,
        texture: impl Fn(usize) -> (i32, u32),
        blend: impl FnOnce() -> i32,
    ) -> Option<Self> {
        use crate::compositor::{BGRA8, R8};
        let mut stages = Self {
            op: inputs.op,
            inputs: inputs.kinds,
            count: 0,
            used: [false; 2],
            formats: [0; 2],
        };
        for slot in 0..inputs.count {
            if crate::stage::textured(inputs.kinds[slot]) {
                let (format, bpp) = texture(slot);
                stages.count = slot as i32 + 1;
                stages.used[slot] = true;
                // Older clients use one byte per pixel with the default format.
                stages.formats[slot] = if format == BGRA8 && bpp == 1 {
                    R8
                } else {
                    format
                };
            }
        }
        // MFWS_BLEND_NONE through MFWS_BLEND_ADC.
        (0..=8).contains(&blend()).then_some(stages)
    }

    pub(crate) fn textures(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        self.slots()
            .take_while(|&slot| (slot as i32) < self.count)
            .map(|slot| (slot, self.formats[slot]))
    }

    fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..2).filter(|&slot| self.used[slot])
    }
}

#[repr(C)]
pub struct Fields {
    surface: Surface,
    source: Source,
}

#[repr(C)]
pub struct Texture {
    client: Client,
    offset: u32,
    pitch: u32,
    alpha_offset: u32,
    alpha_pitch: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Prepared {
    pub inputs: Inputs,
    sources: [Source; 2],
}

// Metadata only. Native operations own all dereferences of client addresses,
// cached mappings and BOs. No slice of this state survives a submission.
pub struct Tables<'a> {
    pub synced: &'a SyncHistory,
    pub uploads: &'a mut [Snapshot; MAX_UPLOADS],
    pub cache: &'a mut Snapshot,
    pub capacity: u32,
}

pub trait Textures {
    fn tables(&mut self) -> Tables<'_>;
    fn fields(&self, slot: usize, format: i32) -> Fields;
    fn texture(&self, slot: usize) -> Texture;
    fn matches(&self, slot: usize, format: i32, binding: Binding) -> bool;
    fn wrap(&mut self, client: Client) -> Handle;
    fn allocate(&mut self, storage: Storage, slot: UploadSlot) -> Handle;
    fn copy(&mut self, slot: usize, format: i32, binding: Binding, cache: bool) -> bool;
    fn held_matches(&self) -> bool;
    fn begin(&mut self) -> bool;
}

fn find(
    textures: &mut impl Textures,
    slot: usize,
    source: &Source,
    cache: bool,
    count: u32,
) -> Option<Binding> {
    let tables = textures.tables();
    let entries = if cache {
        core::slice::from_ref(tables.cache)
    } else {
        &tables.uploads[..count as usize]
    };
    let binding = entries[storage::find(entries, source)?].binding;
    textures
        .matches(slot, source.image.fmt, binding)
        .then_some(binding)
}

impl Prepared {
    pub fn prepare(
        &mut self,
        jobs: &mut impl Jobs,
        textures: &mut impl Textures,
        stages: &Stages,
        target: u32,
    ) -> Result<(), &'static CStr> {
        for slot in stages.slots() {
            let fields = textures.fields(slot, stages.formats[slot]);
            self.inputs
                .prepare(slot as u32, fields.surface, stages.op, target)?;
            let kind = self.inputs.stages[slot].kind;
            if kind == 0 {
                continue;
            }
            self.sources[slot] = fields.source;
            let cache = kind == storage::CACHE;
            let open = jobs.state().open;
            self.inputs.hits[slot] = (cache || open.active)
                && find(textures, slot, &fields.source, cache, open.uploads).is_some();
        }
        self.inputs
            .reserve()
            .then_some(())
            .ok_or(c"upload-ring-cap")
    }

    fn stage(
        &self,
        jobs: &mut impl Jobs,
        textures: &mut impl Textures,
        slot: usize,
        pack_small: bool,
    ) -> Option<Binding> {
        let source = self.sources[slot];
        let stage = &self.inputs.stages[slot];
        let cache = stage.kind == storage::CACHE;
        if cache && !self.inputs.big_miss {
            *jobs.state().cache = true;
            return Some(textures.tables().cache.binding);
        }
        // A switch since reservation can retire the original snapshots. A
        // preceding texture in this very draw may also have staged the input.
        let count = jobs.state().open.uploads;
        if !cache && let Some(hit) = find(textures, slot, &source, false, count) {
            return Some(hit);
        }
        let open = jobs.state().open;
        let usage = Usage::new(open.progress.stream_bytes(), open.small, open.large);
        let storage = stage.place(usage, pack_small, textures.tables().capacity);
        if storage.cache() {
            // Allocation or synchronization can fail after a cache eviction.
            // Only publish the replacement after all planes have been copied.
            *textures.tables().cache = Snapshot::default();
        }
        let offset = storage.offset;
        let large = storage.large();
        // Admission and clear replay can rotate the slot. Snapshot the owner
        // before waiting, since failure recovery can change the recording.
        let state = jobs.state();
        let upload = UploadSlot {
            index: state.queue.slots.current as u32,
            using_large: state.open.large != 0,
        };
        let binding = Binding {
            buffer: Some(textures.allocate(storage, upload)?),
            offset,
            pitch: stage.pitch,
            alpha_offset: stage.alpha_offset,
            alpha_pitch: stage.alpha_pitch,
        };
        if !textures.copy(slot, source.image.fmt, binding, cache) {
            return None;
        }
        let entry = Snapshot { source, binding };
        if cache {
            *textures.tables().cache = entry;
            *jobs.state().cache = true;
        } else {
            jobs.state()
                .open
                .stage(textures.tables().uploads, entry, stage.bytes, large);
        }
        Some(binding)
    }

    fn bind_one(
        &self,
        jobs: &mut impl Jobs,
        textures: &mut impl Textures,
        slot: usize,
        format: i32,
        pack_small: bool,
    ) -> Option<(Binding, Sample)> {
        let kind = self.inputs.stages[slot].kind;
        if kind != 0 {
            let image = self.sources[slot].image;
            let binding = self.stage(jobs, textures, slot, pack_small)?;
            let sample = Sample {
                width: image.width,
                height: image.height,
                pitch: binding.pitch,
                format,
                cached: kind == storage::CACHE,
                ..Sample::default()
            };
            return Some((binding, sample));
        }

        let texture = textures.texture(slot);
        let mut client = texture.client;
        // Picture identity uses the caller's original cleanliness. A previous
        // synchronization can suppress cache maintenance only for the BO.
        let sample = Sample {
            handle: client.handle,
            va: client.va,
            offset: texture.offset,
            generation: client.generation,
            clean: client.clean,
            format,
            ..Sample::default()
        };
        let content = Content {
            handle: client.handle,
            va: client.va,
            generation: client.generation,
        };
        client.clean =
            client.clean || (textures.tables().synced.contains(content) && !jobs.off(c"synctrack"));
        let binding = Binding {
            buffer: Some(textures.wrap(client)?),
            offset: texture.offset,
            pitch: texture.pitch,
            alpha_offset: texture.alpha_offset,
            alpha_pitch: texture.alpha_pitch,
        };
        Some((binding, sample))
    }

    pub fn bind(
        &self,
        jobs: &mut impl Jobs,
        textures: &mut impl Textures,
        stages: &Stages,
        target: u32,
        reads: &[SurfaceRef; 2],
        action: Action,
    ) -> Result<Bound, Failure> {
        match action {
            Action::Continue => {}
            Action::Queue => {
                order::submit(jobs, order::QUEUE);
            }
            Action::Drain => {
                order::submit(jobs, order::DRAIN);
            }
        }
        if runtime::dead() {
            return Err(Failure::Stopped);
        }
        // The submission above may itself have installed a deferred clear.
        let handles = reads.map(|r| r.handle);
        let active = jobs.state().held.active;
        let same = active && textures.held_matches();
        if jobs
            .state()
            .held
            .needed(target, same, &handles[..stages.count as usize])
        {
            order::replay(jobs);
        }
        if runtime::dead() {
            return Err(Failure::Stopped);
        }
        if !jobs.state().open.active && !textures.begin() {
            return Err(Failure::Declined(c"begin-batch"));
        }

        let pack_small = self.inputs.reservation.pack_small(jobs.state().open.small);
        let mut bound = Bound::default();
        for slot in stages.slots() {
            let Some((binding, sample)) =
                self.bind_one(jobs, textures, slot, stages.formats[slot], pack_small)
            else {
                order::submit(jobs, order::DRAIN);
                return Err(Failure::Declined(c"stage-or-foreign"));
            };
            bound.buffers[slot] = binding.buffer;
            bound.offsets[slot] = binding.offset;
            bound.pitch[slot] = binding.pitch;
            bound.alpha_offset[slot] = binding.alpha_offset;
            bound.alpha_pitch[slot] = binding.alpha_pitch;
            bound.samples[slot] = sample;
        }
        Ok(bound)
    }
}

pub enum Failure {
    Stopped,
    Declined(&'static CStr),
}

#[repr(C)]
#[derive(Default)]
pub struct Bound {
    buffers: [Handle; 2],
    offsets: [u32; 2],
    pitch: [u32; 2],
    alpha_offset: [u32; 2],
    alpha_pitch: [u32; 2],
    pub(crate) samples: [Sample; 2],
}

#[repr(C)]
pub struct BlurCopy {
    pub(crate) offset: u32,
    ready: bool,
    pub(crate) allocate: bool,
}

impl Bound {
    #[cfg(not(feature = "comparison"))]
    pub(crate) fn blur_raster(
        &self,
        crop: crate::geometry::Crop,
        offset: u32,
    ) -> Option<crate::v3d::Surface> {
        Some(crate::v3d::raster(
            self.buffers[0]?.as_ptr(),
            offset,
            crop.width,
            crop.height,
            self.pitch[0],
            crate::v3d::RGBA16F,
        ))
    }

    // The synchronous TFU runs outside the asynchronous CL queue. Recheck
    // pending producers after every native wait, including failed waits.
    pub fn blur(
        &self,
        jobs: &mut impl Jobs,
        crop: crate::geometry::Crop,
        capacity: u32,
        mut wait: impl FnMut(i32),
    ) -> BlurCopy {
        for slot in 0..SLOTS {
            if jobs
                .state()
                .queue
                .producing(slot as usize, self.samples[0].handle)
            {
                wait(slot);
            }
        }
        let offset = self.offsets[0]
            .wrapping_add(crop.y.wrapping_mul(self.pitch[0]))
            .wrapping_add(crop.x.wrapping_mul(8));
        BlurCopy {
            offset,
            ready: !runtime::dead(),
            allocate: capacity < crop.bytes,
        }
    }
}

#[repr(C)]
pub struct ResultCode {
    status: i32,
    sequence: u64,
}

pub fn draw(
    jobs: &mut impl Jobs,
    alone: bool,
    initialize: impl FnOnce() -> bool,
    normalise: impl FnOnce() -> Option<Stages>,
    validate: impl FnOnce(&Stages) -> Result<(), &'static CStr>,
    render: impl FnOnce(&Stages) -> Result<bool, Failure>,
    log: impl FnOnce(u32, &CStr),
) -> ResultCode {
    let state = jobs.state();
    if alone && (state.open.active || state.parked.active) {
        return ResultCode {
            status: -1,
            sequence: 0,
        };
    }
    // Each successful step enables the next group of native draw fields.
    // A device failure or stopped renderer has no draw-specific diagnostic.
    let result = if !initialize() {
        Ok(false)
    } else if let Some(stages) = normalise() {
        validate(&stages)
            .map_err(Failure::Declined)
            .and_then(|()| render(&stages))
    } else {
        Err(Failure::Declined(c"normalise/blend"))
    };
    let mut ok = match result {
        Ok(ready) => ready,
        Err(Failure::Stopped) => false,
        Err(Failure::Declined(reason)) => {
            let number = runtime::log_decline();
            if number != 0 {
                log(number, reason);
            }
            false
        }
    };
    let mut sequence = 0;
    if !alone && !ok {
        runtime::declined();
        order::submit(jobs, order::DRAIN);
    } else if alone && jobs.state().open.active {
        order::submit(jobs, order::QUEUE);
        if runtime::dead() {
            ok = false;
        } else if ok && jobs.asynchronous() {
            sequence = jobs.state().queue.latest(false, false);
        }
    }
    ResultCode {
        status: i32::from(ok),
        sequence,
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Stages>() == 28 && align_of::<Stages>() == 4);
    assert!(offset_of!(Stages, op) == 0 && offset_of!(Stages, inputs) == 4);
    assert!(offset_of!(Stages, count) == 12 && offset_of!(Stages, used) == 16);
    assert!(offset_of!(Stages, formats) == 20);
    assert!(size_of::<Fields>() == 136 && align_of::<Fields>() == 8);
    assert!(offset_of!(Fields, surface) == 0 && offset_of!(Fields, source) == 88);
    assert!(size_of::<Texture>() == 48 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, client) == 0 && offset_of!(Texture, offset) == 32);
    assert!(offset_of!(Texture, pitch) == 36 && offset_of!(Texture, alpha_offset) == 40);
    assert!(offset_of!(Texture, alpha_pitch) == 44);
    assert!(size_of::<Prepared>() == 152 && align_of::<Prepared>() == 8);
    assert!(offset_of!(Prepared, inputs) == 0 && offset_of!(Prepared, sources) == 56);
    assert!(size_of::<Bound>() == 128 && align_of::<Bound>() == 8);
    assert!(offset_of!(Bound, buffers) == 0 && offset_of!(Bound, offsets) == 16);
    assert!(offset_of!(Bound, pitch) == 24 && offset_of!(Bound, alpha_offset) == 32);
    assert!(offset_of!(Bound, alpha_pitch) == 40 && offset_of!(Bound, samples) == 48);
    assert!(size_of::<BlurCopy>() == 8 && align_of::<BlurCopy>() == 4);
    assert!(offset_of!(BlurCopy, offset) == 0 && offset_of!(BlurCopy, ready) == 4);
    assert!(offset_of!(BlurCopy, allocate) == 5);
    assert!(size_of::<ResultCode>() == 16 && align_of::<ResultCode>() == 8);
    assert!(offset_of!(ResultCode, status) == 0 && offset_of!(ResultCode, sequence) == 8);
};
