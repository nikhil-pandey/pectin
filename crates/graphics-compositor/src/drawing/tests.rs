//! Upload, binding, producer waits and rendering from drawing_parity.c at 55612380.
#![allow(
    unsafe_code,
    reason = "project initialized client draw, texture and native job descriptors"
)]

#[path = "render_test.rs"]
mod render_test;

use crate::batch::{Content, SurfaceRef, SyncHistory};
use crate::descriptor::{ClientDraw, Source};
use crate::display::Target;
use crate::draw_plan::{Plan, Room};
use crate::drawing::{Bound, Failure, Fields, Prepared, Stages, Tables, Texture, Textures};
use crate::flight::Queue;
use crate::geometry::Crop;
use crate::order::{Jobs, State};
use crate::recording::Recording;
use crate::runtime::tests::{BACKEND, save_counters};
use crate::schedule::HeldClear;
use crate::stage;
use crate::storage::{
    Binding, Buffer, Client, Foreign, Handle, Snapshot, Storage, StreamBuffers, UploadPool,
    UploadSlot,
};
use crate::submission::Slots;
use core::cell::Cell;
use core::ffi::CStr;
use core::ptr::NonNull;
use std::vec;
use std::vec::Vec;

// The C callbacks share a locked queue with the controller. Transfer begin
// and wait effects at its next borrow so callbacks never alias that queue.
#[derive(Default)]
struct Events {
    begin: Cell<Option<Target>>,
    waited: Cell<Option<usize>>,
    active: Cell<bool>,
    cache_reader: Cell<bool>,
    draws: Cell<u32>,
    vertex_offset: Cell<u32>,
    foreign: Cell<u32>,
    sampled: Cell<(Handle, u32)>,
}

struct Controller<'a> {
    events: &'a Events,
    open: Recording,
    parked: Recording,
    queue: Queue,
    held: HeldClear,
    cache: bool,
    no_track: bool,
    finishes: u32,
    drains: u32,
}

fn queue() -> Queue {
    Queue::empty(Slots::indices(0, 0, 0, -1))
}

impl<'a> Controller<'a> {
    fn new(events: &'a Events) -> Self {
        Self {
            events,
            open: Recording::default(),
            parked: Recording::default(),
            queue: queue(),
            held: HeldClear {
                generation: 0,
                handle: 0,
                active: false,
                color: [0.; 4],
            },
            cache: false,
            no_track: false,
            finishes: 0,
            drains: 0,
        }
    }
}

impl Jobs for Controller<'_> {
    fn state(&mut self) -> State<'_> {
        if let Some(target) = self.events.begin.take() {
            self.open.begin(target, 0, 0);
        }
        if let Some(slot) = self.events.waited.take() {
            assert!(self.queue.pending[slot]);
            self.queue.pending[slot] = false;
            if slot == 2 {
                self.queue.pending[8] = false;
            }
        }
        self.events.active.set(self.open.active);
        self.events.draws.set(self.open.progress.draws);
        self.events
            .vertex_offset
            .set(self.open.progress.stream_bytes().0);
        self.events.cache_reader.set(self.queue.cache_readers[1]);
        State {
            open: &mut self.open,
            parked: &mut self.parked,
            queue: &mut self.queue,
            held: &mut self.held,
            cache: &mut self.cache,
            clear: None,
        }
    }

    fn asynchronous(&self) -> bool {
        true
    }
    fn off(&self, name: &CStr) -> bool {
        name == c"synctrack" && self.no_track
    }
    fn copy_job(&mut self, _: bool) {
        unreachable!()
    }
    fn save_clear(&mut self) {
        unreachable!()
    }
    fn begin_clear(&mut self) -> bool {
        unreachable!()
    }

    fn finish(&mut self, _: bool, _: bool) {
        assert!(!self.open.active);
        self.events.active.set(false);
        self.finishes += 1;
    }

    fn wait(&mut self) {
        self.drains += 1;
        self.queue.pending.fill(false);
        self.queue.cache_readers.fill(false);
    }

    fn clock(&self) -> u64 {
        0
    }
    fn elapsed(&self, ns: u64) {
        assert_eq!(ns, 0);
    }
}

#[derive(Clone, Copy)]
struct Buffers {
    compact: Handle,
    vertex: Handle,
    params: Handle,
    big: Handle,
}

impl Buffers {
    fn streams(self) -> StreamBuffers {
        StreamBuffers {
            compact: self.compact,
            vertex: self.vertex,
            params: self.params,
        }
    }
}

struct Data {
    buffers: Buffers,
    pool: UploadPool,
    synced: SyncHistory,
    foreign: Foreign,
    uploads: [Snapshot; 32],
    cache: Snapshot,
    projections: Cell<u32>,
    begins: u32,
    copies: u32,
    changed: bool,
    fail_copy: bool,
    fail_begin: bool,
}

struct Assets<'a> {
    draw: &'a ClientDraw,
    events: &'a Events,
    data: &'a mut Data,
}

impl Textures for Assets<'_> {
    fn tables(&mut self) -> Tables<'_> {
        Tables {
            synced: &self.data.synced,
            uploads: &mut self.data.uploads,
            cache: &mut self.data.cache,
            capacity: self.data.pool.capacity,
        }
    }

    fn fields(&self, slot: usize, format: i32) -> Fields {
        self.data.projections.set(self.data.projections.get() + 1);
        // SAFETY: Both descriptors are initialized, even on a rejected first texture.
        unsafe { Source::fields(&self.draw.textures[slot], format) }
    }

    fn texture(&self, slot: usize) -> Texture {
        // SAFETY: The client buffer supplies both plane layouts and tracking fields.
        unsafe { Source::binding(&self.draw.textures[slot]) }
    }

    fn matches(&self, _: usize, _: i32, binding: Binding) -> bool {
        assert!(binding.buffer.is_some());
        !self.data.changed
    }

    fn wrap(&mut self, client: Client) -> Handle {
        let index = self.data.foreign.sample(client)?;
        self.events.foreign.set(self.data.foreign.trace(0).0);
        let buffer = &self.data.foreign.buffers[index as usize];
        let binding = Some(NonNull::from(buffer).cast());
        self.events.sampled.set((binding, buffer.handle));
        binding
    }

    fn allocate(&mut self, storage: Storage, slot: UploadSlot) -> Handle {
        let buffers = self.data.buffers;
        self.data.pool.acquire(
            storage,
            slot,
            |_| unreachable!(),
            |_, name, _, cached| {
                if cached {
                    assert!(
                        self.data.cache.binding.buffer.is_none() && !self.events.cache_reader.get()
                    );
                    buffers.big
                } else {
                    assert_eq!(name, c"mfws_upload_sm");
                    buffers.compact
                }
            },
            |old| assert_eq!(Some(old), buffers.big),
        )
    }

    fn copy(&mut self, _: usize, _: i32, binding: Binding, cache: bool) -> bool {
        let buffers = self.data.buffers;
        if cache {
            assert!(self.data.cache.binding.buffer.is_none() && !self.events.cache_reader.get());
        }
        assert_eq!(
            binding.buffer,
            if cache { buffers.big } else { buffers.compact }
        );
        self.data.copies += 1;
        !self.data.fail_copy
    }

    fn held_matches(&self) -> bool {
        false
    }

    fn begin(&mut self) -> bool {
        assert!(!self.events.active.get());
        self.data.begins += 1;
        if self.data.fail_begin {
            return false;
        }
        self.events.begin.set(Some(target(&self.draw.dst)));
        self.data.foreign.reset_count();
        self.events.foreign.set(0);
        true
    }
}

fn target(dst: &Source) -> Target {
    // SAFETY: The workload initializes the entire destination including both planes.
    unsafe { Source::target(dst) }
}

fn prepare(
    jobs: &mut Controller<'_>,
    data: &mut Data,
    draw: &ClientDraw,
    stages: &Stages,
) -> Result<Prepared, &'static CStr> {
    let mut prepared = Prepared::default();
    let mut assets = Assets {
        draw,
        events: jobs.events,
        data,
    };
    prepared.prepare(jobs, &mut assets, stages, draw.dst.reference.handle)?;
    Ok(prepared)
}

fn bind(
    jobs: &mut Controller<'_>,
    data: &mut Data,
    draw: &ClientDraw,
    stages: &Stages,
    prepared: Prepared,
    split: bool,
) -> Result<Bound, &'static CStr> {
    let room = Room::binding(jobs.open.active, jobs.cache, split, data.buffers.streams());
    let action = Plan::binding().action(&prepared.inputs, &room, &jobs.queue.cache_readers, &[]);
    let reads = draw.textures.each_ref().map(|s| SurfaceRef {
        handle: s.reference.handle,
        surface_id: 0,
    });
    let mut assets = Assets {
        draw,
        events: jobs.events,
        data,
    };
    match prepared.bind(
        jobs,
        &mut assets,
        stages,
        draw.dst.reference.handle,
        &reads,
        action,
    ) {
        Ok(bound) => Ok(bound),
        Err(Failure::Declined(reason)) => Err(reason),
        Err(Failure::Stopped) => panic!("binding stopped without a reason"),
    }
}

fn uploads_and_switches(
    jobs: &mut Controller<'_>,
    data: &mut Data,
    draw: &mut ClientDraw,
    stages: &mut Stages,
    pixels: &[u8],
) {
    assert_eq!(prepare(jobs, data, draw, stages).err(), Some(c"tex-dims"));
    assert_eq!(data.projections.get(), 1);
    draw.textures.fill(Source {
        width: 8,
        height: 8,
        pitch: 32,
        len: 256,
        bpp: 4,
        cpu: pixels.as_ptr(),
        ..Source::default()
    });
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    let bound = bind(jobs, data, draw, stages, prepared, false).unwrap();
    assert_eq!((data.begins, jobs.open.uploads, data.copies), (1, 1, 1));
    assert_eq!(bound.buffers[0], bound.buffers[1]);
    assert_eq!(bound.offsets[0], bound.offsets[1]);
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert_eq!(prepared.inputs.hits, [true, true]);
    bind(jobs, data, draw, stages, prepared, true).unwrap();
    assert_eq!(
        (data.begins, jobs.finishes, jobs.open.uploads, data.copies),
        (2, 1, 1, 2)
    );

    stages.used[1] = false;
    stages.count = 1;
    data.changed = true;
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert!(!prepared.inputs.hits[0]);
    bind(jobs, data, draw, stages, prepared, false).unwrap();
    assert_eq!((data.copies, jobs.open.uploads), (3, 2));
    data.changed = false;

    draw.textures[0] = Source {
        width: 2048,
        height: 1536,
        pitch: 8192,
        len: pixels.len() as u32,
        bpp: 4,
        cpu: pixels.as_ptr(),
        ..Source::default()
    };
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert!(prepared.inputs.big_miss);
    let bound = bind(jobs, data, draw, stages, prepared, false).unwrap();
    assert!(jobs.cache && bound.samples[0].cached);
    assert_eq!(
        (data.copies, data.cache.binding.buffer),
        (4, data.buffers.big)
    );
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert!(!prepared.inputs.big_miss);
    let bound = bind(jobs, data, draw, stages, prepared, false).unwrap();
    assert_eq!((data.copies, bound.buffers[0]), (4, data.buffers.big));

    jobs.queue.pending[1] = true;
    jobs.queue.cache_readers[1] = true;
    data.changed = true;
    data.fail_copy = true;
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert!(prepared.inputs.big_miss);
    assert_eq!(
        bind(jobs, data, draw, stages, prepared, false).err(),
        Some(c"stage-or-foreign")
    );
    assert_eq!((data.copies, jobs.drains), (5, 2));
    assert!(data.cache.binding.buffer.is_none() && !jobs.open.active);
    data.changed = false;
    data.fail_copy = false;
    data.fail_begin = true;
    let prepared = prepare(jobs, data, draw, stages).unwrap();
    assert!(prepared.inputs.big_miss);
    assert_eq!(
        bind(jobs, data, draw, stages, prepared, false).err(),
        Some(c"begin-batch")
    );
    assert_eq!(data.copies, 5);
    data.fail_begin = false;
}

fn source_generations(
    jobs: &mut Controller<'_>,
    data: &mut Data,
    draw: &mut ClientDraw,
    stages: &Stages,
) -> Bound {
    draw.textures[0] = Source {
        reference: SurfaceRef {
            handle: 47,
            surface_id: 32,
        },
        va: 4096,
        width: 8,
        height: 8,
        pitch: 32,
        len: 512,
        bpp: 4,
        offset: 16,
        alpha_offset: 44,
        alpha_pitch: 19,
        ..Source::default()
    };
    let content = Content {
        handle: 47,
        va: 4096,
        generation: 7,
    };
    data.synced
        .record(content, false, draw.dst.reference.handle);
    let mut bound = Bound::default();
    for flags in 0..8 {
        jobs.no_track = flags & 1 != 0;
        draw.textures[0].generation = 7 + ((flags >> 1) & 1);
        draw.textures[0].clean = ((flags >> 2) & 1) as u8;
        let prepared = prepare(jobs, data, draw, stages).unwrap();
        bound = bind(jobs, data, draw, stages, prepared, true).unwrap();
        let src = &draw.textures[0];
        let expected_clean = src.clean != 0
            || (data.synced.contains(Content {
                generation: src.generation,
                ..content
            }) && !jobs.no_track);
        let buffer = &data.foreign.buffers[0];
        assert_eq!(bound.buffers[0], Some(NonNull::from(buffer).cast()));
        assert_eq!(buffer.no_sync, expected_clean);
        let sample = bound.samples[0];
        assert_eq!(
            (sample.clean, sample.generation),
            (src.clean != 0, src.generation)
        );
        assert_eq!(
            (sample.handle, sample.offset),
            (src.reference.handle, src.offset)
        );
        assert_eq!((bound.offsets[0], bound.pitch[0]), (src.offset, src.pitch));
        assert_eq!(
            (bound.alpha_offset[0], bound.alpha_pitch[0]),
            (src.alpha_offset, src.alpha_pitch)
        );
    }
    bound
}

const CROP: Crop = Crop {
    x: 24,
    y: 29,
    width: 43,
    height: 38,
    bytes: 20480,
};

fn blur_copies(jobs: &mut Controller<'_>, mut bound: Bound, handle: u32) {
    bound.offsets[0] = 128;
    bound.pitch[0] = 2048;
    let producers: [u32; 24] = core::array::from_fn(|i| handle + i as u32 % 2);
    for (slot, producer) in producers.into_iter().enumerate() {
        jobs.queue.set_producer(slot, producer);
    }
    for size in [0, CROP.bytes - 1, CROP.bytes, CROP.bytes + 1] {
        // Original draw_locked producer scan. Waiting on slot 2 also retires slot 8.
        let mut pending = [true; 24];
        let mut expected = Vec::new();
        for (slot, producer) in producers.into_iter().enumerate() {
            if pending[slot] && producer == handle {
                expected.push(slot);
                pending[slot] = false;
                if slot == 2 {
                    pending[8] = false;
                }
            }
        }
        let offset = bound.offsets[0] + CROP.y * bound.pitch[0] + CROP.x * 8;
        jobs.queue.pending.fill(true);
        let events = jobs.events;
        let mut waits = Vec::new();
        let actual = bound.blur(jobs, CROP, size, |slot| {
            assert!((0..24).contains(&slot));
            waits.push(slot as usize);
            events.waited.set(Some(slot as usize));
        });
        jobs.state();
        assert_eq!(actual.offset, offset);
        assert!(actual.ready);
        assert_eq!(actual.allocate, size == 0 || size < CROP.bytes);
        assert_eq!(waits, expected);
    }
}

#[test]
fn compositor_drawing() {
    let _guard = BACKEND.lock().unwrap();
    let _saved = save_counters();
    let events = Events::default();
    let mut jobs = Controller::new(&events);
    let mut storage: [Buffer; 4] = Default::default();
    let [compact, vertex, params, big] = storage.each_mut().map(|b| Some(NonNull::from(b).cast()));
    let mut data = Data {
        buffers: Buffers {
            compact,
            vertex,
            params,
            big,
        },
        pool: UploadPool::with_compact(compact),
        synced: SyncHistory::empty(),
        foreign: Foreign::flight_sources(0),
        uploads: Default::default(),
        cache: Snapshot::default(),
        projections: Cell::new(0),
        begins: 0,
        copies: 0,
        changed: false,
        fail_copy: false,
        fail_begin: false,
    };
    let mut draw = ClientDraw::default();
    draw.dst.reference.handle = 900;
    let mut stages = Stages {
        op: stage::IMG,
        inputs: [0; 2],
        count: 2,
        used: [true; 2],
        formats: [0; 2],
    };
    let pixels = vec![0; 2048 * 1536 * 4];
    uploads_and_switches(&mut jobs, &mut data, &mut draw, &mut stages, &pixels);
    let bound = source_generations(&mut jobs, &mut data, &mut draw, &stages);
    blur_copies(&mut jobs, bound, data.foreign.buffers[0].handle);
    render_test::clear_paths();
    render_test::render_paths(&mut jobs, &mut data);
}
