//! Clear selection and full draw recording from drawing_parity.c at 55612380.
use super::{Assets, Buffers, CROP, Controller, Data, Events, queue, target};
use crate::batch::SurfaceRef;
use crate::compositor::{BGRA8, RG16U, RGBA16F, RGBA16F_RAW};
use crate::descriptor::{ClientDraw, Source};
use crate::draw_job::ActiveJob;
use crate::draw_plan::{Action, Bindings, Inputs, Plan, Room};
use crate::drawing::render::{self, Renderer};
use crate::drawing::{BlurCopy, Bound, Failure, Stages};
use crate::geometry::{Crop, Rect};
use crate::inputs;
use crate::order::{self, Jobs};
use crate::params::Params;
use crate::pipeline::Pipeline;
use crate::recording::Recording;
use crate::runtime::{
    self,
    tests::{clear_counts, draw_counts},
};
use crate::schedule::Pending;
use crate::stage::{self, Raster};
use crate::storage::{Buffer, Handle, Selected, StreamBuffers};
use crate::validation::presentation::{self, Color, Quad};
use core::cell::Cell;
use core::ptr::{NonNull, from_ref};

#[derive(Debug, PartialEq)]
struct ClearResult {
    success: bool,
    attempts: u32,
    replacements: u32,
    starts: u32,
    fallbacks: u32,
    finishes: u32,
    active: bool,
    clear: bool,
    draws: u64,
    hardware: u64,
    color: [u32; 4],
}

fn clear(flags: u32, reference: bool) -> ClearResult {
    let events = Events::default();
    let mut jobs = Controller::new(&events);
    let input = Color([-1., 0.5, 2., 1.]);
    let dst = Source {
        reference: SurfaceRef {
            handle: 41,
            surface_id: 0,
        },
        va: 8192,
        width: 64,
        height: 32,
        bpp: 4,
        pitch: 512,
        len: 16384,
        fmt: if flags & 1 != 0 {
            RG16U
        } else if flags & 2 != 0 {
            RGBA16F
        } else {
            BGRA8
        },
        ..Source::default()
    };
    jobs.open.active = flags & 4 != 0;
    jobs.open.target = target(&dst);
    jobs.open.target.va += u32::from(flags & 8 != 0);
    jobs.open.progress.draws = u32::from(flags & 16 != 0);
    let fail_begin = flags & 32 != 0;
    let locked = Cell::new(false);
    let color = Cell::new(None);
    let mut attempts = 0;
    let mut replacements = 0;
    let mut starts = 0;
    let mut fallbacks = 0;
    let before = clear_counts();
    let mut hardware = |conn, value: &Color| {
        assert_eq!(conn, 47);
        assert!(!locked.replace(true));
        attempts += 1;
        let mut replace = || {
            assert!(locked.get() && events.active.get());
            replacements += 1;
            color.set(Some(value.0));
        };
        let mut begin = || {
            assert!(locked.get() && !events.active.get());
            starts += 1;
            if fail_begin {
                return false;
            }
            events.begin.set(Some(target(&dst)));
            color.set(Some(value.0));
            true
        };
        let ok = if reference {
            // Original mfws_clear used the same order controller to decide
            // whether an active clear could change color without submission.
            let ready = match order::clear(&mut jobs, &target(&dst)) {
                order::Clear::Replace => {
                    replace();
                    true
                }
                order::Clear::Begin => begin(),
                order::Clear::Reject => false,
            };
            if ready {
                runtime::drawn(0, true);
            }
            ready
        } else {
            render::hardware_clear(&mut jobs, target(&dst), replace, begin)
        };
        locked.set(false);
        ok
    };
    let mut fallback = |conn, quad: &Quad| {
        assert_eq!(conn, 47);
        assert!(!locked.get());
        fallbacks += 1;
        let expected = presentation::quad(dst.width, dst.height, Color([0., 0.5, 1., 1.]), false);
        assert_eq!(quad.bytes(), expected.bytes());
        true
    };
    // SAFETY: The destination supplies all initialized fields of a clear.
    let surface = unsafe { Source::clear_fields(&dst) };
    let success = if reference {
        let plan = surface.clear(input);
        if plan.action == presentation::REJECT {
            false
        } else if plan.action == presentation::HARDWARE && hardware(47, &plan.color) {
            true
        } else {
            fallback(
                47,
                &presentation::quad(dst.width, dst.height, plan.color, false),
            )
        }
    } else {
        render::clear(
            surface,
            input,
            |value| hardware(47, value),
            |quad| fallback(47, quad),
        )
    };
    jobs.state();
    let after = clear_counts();
    ClearResult {
        success,
        attempts,
        replacements,
        starts,
        fallbacks,
        finishes: jobs.finishes,
        active: jobs.open.active,
        clear: color.get().is_some(),
        draws: after.0 - before.0,
        hardware: after.1 - before.1,
        color: color.get().unwrap_or_default().map(f32::to_bits),
    }
}

pub(super) fn clear_paths() {
    for flags in 0..64 {
        let expected = clear(flags, true);
        assert_eq!(clear(flags, false), expected, "clear flags {flags}");
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Fault {
    Success,
    Clipped,
    Limit,
    NoPipe,
    Empty,
    AllocFailed,
    CopyFailed,
    EncodeFailed,
}

#[derive(Default)]
struct Calls {
    selected: u32,
    compiled: u32,
    emitted: u32,
    copied: u32,
    encoded: u32,
    destroyed: u32,
    traced: Cell<u32>,
}

struct Encoder<'a> {
    draw: &'a ClientDraw,
    stages: &'a Stages,
    events: &'a Events,
    buffers: Buffers,
    fault: Fault,
    calls: Calls,
    pipeline: Handle,
    tiled: Handle,
    previous: NonNull<Buffer>,
    replacement: NonNull<Buffer>,
    slot: Option<NonNull<Buffer>>,
    params: Params,
}

impl Renderer for Encoder<'_> {
    fn switch(&mut self, track: bool, blur: bool) -> [SurfaceRef; 2] {
        assert!(track && blur);
        self.calls.selected += 1;
        [self.draw.textures[0].reference, SurfaceRef::default()]
    }

    fn raster(&self, limit: u32) -> Raster {
        // SAFETY: The scripted draw supplies its complete raster description.
        unsafe { ClientDraw::raster(from_ref(self.draw).cast()) }.raster(limit)
    }

    fn settings(&self, raster: &Raster) -> Pipeline {
        // SAFETY: The initialized draw, blur stages and accepted raster remain
        // live and immutable for the whole pipeline settings projection.
        unsafe {
            inputs::Inputs::project(from_ref(self.draw).cast()).settings(
                self.stages,
                raster,
                |_| false,
            )
        }
    }

    fn crop(&self, crop: &mut Crop) -> bool {
        *crop = CROP;
        true
    }

    fn keys(&mut self) -> (u64, u32, bool) {
        (1 << 47, 1, false)
    }

    fn pipeline(&mut self, key: u64) -> Handle {
        self.calls.compiled += 1;
        assert_ne!(key & (1 << 47), 0);
        assert_eq!(key & (1 << 46) != 0, self.events.draws.get() == 0);
        if self.fault == Fault::NoPipe {
            None
        } else {
            self.pipeline
        }
    }

    fn action(&self, plan: &Plan, inputs: &Inputs, room: Room, readers: &Pending) -> Action {
        let mut job = [None; 1];
        let foreign = self.events.foreign.get();
        let active = ActiveJob {
            job: job.as_mut_ptr().cast(),
            buffers: job.as_ptr(),
            count: &0,
            foreign: &foreign,
            second_store: &false,
            copy: &false,
        };
        // SAFETY: All controls are live, the active BO prefix is empty,
        // and the synchronous queries leave the job unchanged.
        unsafe {
            active.check(
                room,
                || self.streams(),
                |current, bcl, indirect| {
                    assert!(self.events.active.get());
                    assert_eq!(current, job.as_ptr().cast());
                    assert_eq!((bcl, indirect), (1024, 4096));
                    true
                },
                |room, buffers| plan.action(inputs, room, readers, buffers),
            )
        }
    }

    fn streams(&self) -> StreamBuffers {
        self.buffers.streams()
    }

    fn emit(
        &mut self,
        raster: &Raster,
        bound: &Bound,
        streams: &Selected,
        bytes: u32,
        key: u64,
        clip: &mut Rect,
    ) -> u32 {
        assert_eq!(
            self.events.sampled.get(),
            (bound.buffers[0], self.draw.textures[0].reference.handle)
        );
        assert_eq!(streams.vertex, self.buffers.compact);
        assert_eq!((key, bytes), (1 << 47, 2048));
        assert_eq!((clip.x1, clip.y1, raster.triangles), (64, 64, 2));
        clip.x1 = 48;
        self.calls.emitted += 1;
        if self.fault == Fault::Empty { 0 } else { 3 }
    }

    fn capacity(&self) -> u32 {
        // SAFETY: Both possible slot buffers outlive this encoder.
        self.slot.map_or(0, |bo| unsafe { bo.as_ref().size })
    }
    fn wait(&mut self, _: i32) {
        unreachable!()
    }

    fn blur(&mut self, _: &Bound, crop: Crop, copy: BlurCopy) -> Result<Handle, Failure> {
        let surface = render::copy_blur(
            &mut self.slot,
            copy.allocate,
            |old| assert_eq!(old, self.previous),
            || {
                // SAFETY: This call owns the replacement exclusively until
                // allocation has initialized it and transferred it to the slot.
                unsafe {
                    crate::blur::allocate(crop.bytes, |bytes, name, map| {
                        assert_eq!((bytes, name, map), (20480, c"mfws_blur", false));
                        self.calls.copied += 1;
                        (*self.replacement.as_ptr()).size = bytes;
                        (self.fault != Fault::AllocFailed).then_some(self.replacement)
                    })
                }
            },
            |bo| {
                assert_eq!(bo, self.replacement);
                // SAFETY: A successful allocation placed this live BO in the slot.
                assert!(unsafe { bo.as_ref().no_sync });
                assert_eq!(copy.offset, crop.y * 2048 + crop.x * 8);
                if self.fault == Fault::CopyFailed {
                    None
                } else {
                    self.tiled
                }
            },
        )?;
        self.params.crop(crop.x, crop.y, crop.width, crop.height);
        Ok(surface)
    }

    fn encode(&mut self, plan: &Plan, _: &Raster, bound: &Bound, bindings: &Bindings) -> bool {
        assert_eq!(bindings.pipeline, self.pipeline);
        assert_eq!(bindings.vertex, self.buffers.compact);
        assert_eq!(
            (bindings.width, bindings.height, bindings.clip.x1),
            (64, 64, 48)
        );
        assert_eq!(bindings.vertex_offset, self.events.vertex_offset.get());
        assert_eq!(bindings.count, 3);
        assert_eq!(bindings.textures, [bound.buffers[0], None]);
        assert_eq!(bindings.tiled, if plan.tiled { self.tiled } else { None });
        self.calls.encoded += 1;
        self.fault != Fault::EncodeFailed
    }

    fn destroy(&mut self) {
        self.calls.destroyed += 1;
    }

    fn trace(&self, clip: Rect, crop: Crop, tiled: bool) {
        assert!(tiled && clip.x1 == 48 && crop.width == 43);
        self.calls.traced.set(self.calls.traced.get() + 1);
    }
}

pub(super) fn render_paths(jobs: &mut Controller<'_>, data: &mut Data) {
    use Fault::*;
    let stages = Stages {
        op: stage::BLUR,
        count: 1,
        inputs: [0; 2],
        used: [true, false],
        formats: [RGBA16F_RAW, 0],
    };
    let mut draw = ClientDraw {
        op: stage::BLUR,
        blur_taps: 4,
        blur_sym: 2,
        strip: 1,
        clip_y1: 64,
        ..ClientDraw::default()
    };
    draw.dst.reference.handle = 900;
    draw.dst.width = 64;
    draw.dst.height = 64;
    draw.textures[0] = Source {
        reference: SurfaceRef {
            handle: 6,
            surface_id: 0,
        },
        va: 4096,
        len: 2048 * 256,
        pitch: 2048,
        height: 256,
        width: 256,
        fmt: RGBA16F_RAW,
        linear: 1,
        normalized: 1,
        clean: 1,
        ..Source::default()
    };
    let target = target(&draw.dst);
    jobs.queue = queue();
    let mut previous = Buffer::default();
    previous.size = 1024;
    let mut replacement = Buffer::default();
    let mut pipeline = 0_u64;
    let mut tiled = 0_u64;
    for fault in [
        Success,
        Clipped,
        Limit,
        NoPipe,
        Empty,
        AllocFailed,
        CopyFailed,
        EncodeFailed,
    ] {
        jobs.open = Recording::default();
        draw.clip_x1 = if fault == Clipped { 0 } else { 64 };
        draw.count = if fault == Limit { 4372 } else { 4 };
        let previous = NonNull::from(&mut previous);
        let mut encoder = Encoder {
            draw: &draw,
            stages: &stages,
            events: jobs.events,
            buffers: data.buffers,
            fault,
            calls: Calls::default(),
            pipeline: Some(NonNull::from(&mut pipeline).cast()),
            tiled: Some(NonNull::from(&mut tiled).cast()),
            previous,
            replacement: NonNull::from(&mut replacement),
            slot: Some(previous),
            // SAFETY: The parameter block contains only numeric fields and opaque bytes.
            params: unsafe { core::mem::zeroed() },
        };
        let mut assets = Assets {
            draw: &draw,
            events: jobs.events,
            data,
        };
        assert!(core::ptr::eq(encoder.draw, assets.draw));
        let before = draw_counts().0;
        let result = render::record(jobs, &mut assets, &mut encoder, &stages, &target);
        let calls = &encoder.calls;
        assert_eq!(calls.selected, 1);
        assert_eq!(
            matches!(result, Ok(true)),
            matches!(fault, Success | Clipped | Empty)
        );
        assert_eq!(calls.compiled, u32::from(!matches!(fault, Clipped | Limit)));
        assert_eq!(calls.emitted, u32::from(fault == Success || fault >= Empty));
        assert_eq!(
            calls.copied,
            u32::from(fault == Success || fault >= AllocFailed)
        );
        assert_eq!(
            calls.encoded,
            u32::from(matches!(fault, Success | EncodeFailed))
        );
        assert_eq!(calls.destroyed, u32::from(fault == EncodeFailed));
        assert_eq!(calls.traced.get(), u32::from(fault == Success));
        // Destruction and tracing are terminal callbacks. Check the recording
        // directly once the controller releases its mutable borrow.
        if calls.destroyed != 0 {
            assert!(!jobs.open.active);
        }
        if calls.traced.get() != 0 {
            assert_eq!(jobs.open.progress.draws, 1);
        }
        let reason = match result {
            Err(Failure::Declined(reason)) => Some(reason),
            _ => None,
        };
        let expected = match fault {
            NoPipe => Some(c"pipe-compile"),
            AllocFailed => Some(c"blur-uif-alloc"),
            CopyFailed => Some(c"blur-uif-copy"),
            _ => None,
        };
        assert_eq!(reason, expected);
        if fault == Success {
            assert!(matches!(
                render::record(jobs, &mut assets, &mut encoder, &stages, &target),
                Ok(true)
            ));
            let calls = &encoder.calls;
            assert_eq!((calls.copied, calls.encoded, calls.traced.get()), (1, 2, 1));
            assert_eq!(jobs.open.progress.stream_bytes(), (240, 4096));
        }
        assert_eq!(
            draw_counts().0 - before,
            if fault == Success { 2 } else { 0 }
        );
    }
}
