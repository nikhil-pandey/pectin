//! Standalone tiles, in-job presentation and detach from scanout_parity.c at 288bced8.
use super::{Displays, Pair, Scanout, Source, Surface, Target};
use crate::batch::SurfaceRef;
use crate::damage_ffi::copy_scanout;
use crate::display::{Conversion, Output, Presentation, conversion};
use crate::draw_job::ActiveJob;
use crate::draw_plan::{Bindings, Progress, Room};
use crate::flight::Queue;
use crate::geometry::Rect;
use crate::order::{self, Jobs, State};
use crate::picture::Drawn;
use crate::recording::{self, Recording};
use crate::records_test::scanout_bytes;
use crate::rings::Usage;
use crate::runtime::{
    self,
    tests::{BACKEND, draw_counts, save_counters},
};
use crate::scanout::{self, Request};
use crate::schedule::HeldClear;
use crate::storage::{Handle, StreamBuffers};
use crate::submission::{Recovery, Slots};
use crate::validation::presentation::{Color, Quad, quad};
use core::cell::{Cell, RefCell};
use core::ffi::CStr;
use core::ptr::{NonNull, from_ref, null};
use std::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Tiles,
    Bgra,
    Half,
    Detach,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scenario {
    Ready,
    Inactive,
    Uninitialized,
    Dead,
    Disabled,
    Unpaired,
    WrongHandle,
    Parked,
    Deferred,
    Clear,
    FailSubmit,
    FailBegin,
    FailCopy,
    FailRoom,
    FailPipeline,
    FailDraw,
    Stored,
    Mismatch,
}
use Scenario::*;

#[derive(Debug, PartialEq)]
struct Outcome {
    events: Vec<u8>,
    accepted: bool,
    active: bool,
    parked: bool,
    held: bool,
    paired: bool,
    dead: bool,
    streams: (u32, u32),
    progress: (u32, u32),
    draws: u64,
    tris: u64,
    damage: [Rect; 96],
    draw: [u8; 1360],
}

struct Call {
    op: Operation,
    scenario: Scenario,
    count: i32,
    src: Source,
    back: Source,
    handles: [Handle; 4],
    events: RefCell<Vec<u8>>,
    damage: RefCell<[Rect; 96]>,
    copied: RefCell<[Rect; 96]>,
    draw: Cell<[u8; 1360]>,
    active: Cell<bool>,
    draws: Cell<u32>,
    begin: Cell<bool>,
    failed: Cell<bool>,
    destroyed: Cell<bool>,
}

impl Call {
    fn note(&self, event: u8) {
        let mut events = self.events.borrow_mut();
        assert!(events.len() < 32);
        events.push(event);
    }
    fn fields(&self) -> (Surface, Surface) {
        // SAFETY: Both descriptors initialize every field of the selected layout.
        unsafe {
            (
                Source::display_fields(&self.src),
                Source::display_fields(&self.back),
            )
        }
    }
    fn scanout(&self) -> Scanout {
        // SAFETY: The back surface has a complete single-plane display layout.
        unsafe { Source::scanout(&self.back) }
    }
    fn streams(&self) -> StreamBuffers {
        let [compact, vertex, params, _] = self.handles;
        StreamBuffers {
            compact,
            vertex,
            params,
        }
    }
    fn room(&self, bcl: u32, indirect: u32) -> bool {
        assert_eq!((bcl, indirect), (1024, 4096));
        self.note(b'L');
        self.scenario != FailRoom
    }
    fn reference_damage(&self) -> Vec<Rect> {
        self.damage.borrow()[..self.count as usize].to_vec()
    }
}

impl Request for Call {
    fn output(&self) -> Output {
        assert!(self.active.get());
        self.note(b'Q');
        Output {
            handle: 8,
            draws: self.draws.get(),
            second: self.src.fmt == 5,
            stored: self.scenario == Stored,
            copy: self.op == Operation::Detach,
        }
    }
    fn target(&self) -> Target {
        // SAFETY: All target fields of the descriptor, including both planes, are initialized.
        unsafe { Source::target(&self.src) }
    }
    fn damage(&self, out: &mut [Rect]) -> bool {
        let absent = !(1..=96).contains(&self.count)
            || (self.op == Operation::Half
                && matches!(self.scenario, FailDraw | FailRoom | FailPipeline));
        let damage = self.damage.borrow();
        let pointer = if absent { null() } else { damage.as_ptr() };
        // SAFETY: Non-null pointers lend the complete initialized list, disjoint from out.
        unsafe { copy_scanout(pointer, self.count, out) }
    }
    fn begin(&self) -> bool {
        assert!(!self.active.get());
        self.note(b'B');
        if self.scenario == FailBegin {
            return false;
        }
        self.begin.set(true);
        self.active.set(true);
        true
    }
    fn copy(&self, display: &Scanout, damage: &[Rect], standalone: bool) -> bool {
        assert_eq!((display.client.handle, display.offset), (8, 128));
        assert!(self.active.get() && damage.len() <= 96);
        self.note(if standalone { b'A' } else { b'X' });
        self.copied.borrow_mut()[..damage.len()].copy_from_slice(damage);
        self.scenario != FailCopy
    }
    fn conversion(&self, room: Room) -> Conversion {
        let job = [self.handles[0], self.handles[2]];
        let active = ActiveJob {
            job: from_ref(&job).cast_mut().cast(),
            buffers: job.as_ptr(),
            count: &2,
            foreign: &0,
            second_store: &false,
            copy: &false,
        };
        let has_room = |current, bcl, indirect| {
            assert!(self.active.get());
            assert_eq!(current, from_ref(&job).cast());
            self.room(bcl, indirect)
        };
        // SAFETY: The job, controls and streams live throughout this read-only call.
        unsafe { active.check(room, || self.streams(), has_room, conversion) }
    }
    fn pipeline(&self, key: u64) -> Handle {
        assert_eq!(key, 1 << 60);
        self.note(b'P');
        if self.scenario == FailPipeline {
            None
        } else {
            self.handles[3]
        }
    }
    fn encode(&self, bindings: &Bindings, vertices: &Quad) -> bool {
        let expected = quad(0, 0, Color([0.; 4]), true);
        assert_eq!(vertices.bytes(), expected.bytes());
        self.note(b'E');
        self.draw.set(scanout_bytes(bindings));
        // The conversion must use the new coverage after this draw.
        self.damage.borrow_mut()[0].x0 += 1;
        self.failed.set(self.scenario == FailDraw);
        self.scenario != FailDraw
    }
    fn store(&self, damage: &[Rect]) {
        assert!(damage.len() <= 96);
        self.note(b'S');
        self.copied.borrow_mut()[..damage.len()].copy_from_slice(damage);
    }
    fn destroy(&self, reset_twin: bool) {
        self.destroyed.set(true);
        self.note(if reset_twin { b'Z' } else { b'K' });
    }
}

struct Driver<'a> {
    call: &'a Call,
    open: Recording,
    parked: Recording,
    queue: Queue,
    held: HeldClear,
    cache: bool,
    clear: bool,
}

impl Jobs for Driver<'_> {
    fn state(&mut self) -> State<'_> {
        // Apply each native callback's effects before the controller can
        // access this state again. The script never aliases a state borrow.
        if self.call.begin.take() {
            self.clear = false;
            self.open.begin(self.call.target(), 0, 0);
        }
        if self.call.failed.take() {
            recording::lost(
                &mut self.open,
                &mut self.parked,
                &mut self.queue.slots,
                &mut [Drawn::default(); 256],
                |_| panic!("unexpected AIR receipt"),
            );
            runtime::failure(&mut Recovery::default(), &mut self.held, 0);
        }
        if self.call.destroyed.take() {
            assert!(!self.open.active);
        }
        self.call.active.set(self.open.active);
        self.call.draws.set(self.open.progress.draws);
        State {
            open: &mut self.open,
            parked: &mut self.parked,
            queue: &mut self.queue,
            held: &mut self.held,
            cache: &mut self.cache,
            clear: self.clear.then_some([0.; 4]),
        }
    }
    fn asynchronous(&self) -> bool {
        true
    }
    fn off(&self, word: &CStr) -> bool {
        if word == c"clearfold" {
            return false;
        }
        self.call.note(if word == c"onepass" { b'O' } else { b'T' });
        self.call.scenario == Disabled
    }
    fn copy_job(&mut self, restoring: bool) {
        assert!(restoring);
        self.call.note(b'R');
        self.open.clone_from(&self.parked);
    }
    fn save_clear(&mut self) {
        self.call.note(b'H');
    }
    fn begin_clear(&mut self) -> bool {
        assert!(!self.held.active && !self.open.active);
        self.call.note(b'C');
        self.open.active = true;
        self.open.progress.draws = 0;
        self.clear = true;
        true
    }
    fn finish(&mut self, discard: bool, _: bool) {
        assert!(!self.open.active);
        self.call.note(if discard { b'D' } else { b'F' });
        // A standalone copy should already have saved its original damage.
        self.call.damage.borrow_mut()[0].x0 += 1;
        if self.call.scenario == FailSubmit {
            runtime::backend_ready(false);
        }
    }
    fn wait(&mut self) {
        self.call.note(b'W');
    }
    fn clock(&self) -> u64 {
        0
    }
    fn elapsed(&self, ns: u64) {
        assert_eq!(ns, 0);
    }
}

// Original scanout control flow, with the same low-level probes as the
// controller. The reference takes independent snapshots of damage and streams.
impl Driver<'_> {
    fn reference_tiles(&mut self, initialized: bool) -> bool {
        let call = self.call;
        if !initialized || runtime::dead() || !(1..=96).contains(&call.count) {
            return false;
        }
        let (src, back) = call.fields();
        if !src.can_copy_tiles(&back, call.count) || self.off(c"tilecopy") {
            return false;
        }
        let damage = call.reference_damage();
        order::restore(self);
        order::replay(self);
        order::submit(self, 0);
        if runtime::dead() || self.state().held.active || !call.begin() {
            return false;
        }
        if !call.copy(&call.scanout(), &damage, true) {
            self.state().open.active = false;
            call.destroy(true);
            return false;
        }
        Presentation::STANDALONE.record(&mut self.state().open.progress);
        true
    }

    fn reference_present(&mut self, displays: &Displays, initialized: bool, handle: u32) -> bool {
        let call = self.call;
        order::restore(self);
        if !initialized || runtime::dead() || !self.state().open.active {
            return false;
        }
        let src = call.target();
        let mode = call
            .output()
            .present(&self.open.target, &src, handle, call.count);
        if mode == Presentation::REJECT {
            return false;
        }
        if mode == Presentation::COPY {
            if src.handle == 0 || self.off(c"onepass") {
                return false;
            }
            let Some(twin) = displays.find(&src) else {
                return false;
            };
            if twin.client.handle != handle || !call.copy(twin, &call.reference_damage(), false) {
                return false;
            }
        } else {
            if self.off(c"onepass") {
                return false;
            }
            let used = self.open.progress.stream_bytes();
            let mut room = Room::with_usage(Usage::new(used, 0, 0));
            room.active = true;
            room.count = 2;
            room.streams = call.streams();
            room.commands_fit = call.room(1024, 4096);
            let plan = conversion(&room, &[call.handles[0], call.handles[2]]);
            if plan.key == 0 {
                return false;
            }
            let Some(pipeline) = call.pipeline(plan.key) else {
                return false;
            };
            let bindings = Bindings {
                pipeline: Some(pipeline),
                vertex: plan.streams.vertex,
                params: plan.streams.params,
                vertex_offset: used.0,
                param_offset: plan.streams.param_offset,
                count: 6,
                width: src.width,
                height: src.height,
                ..Bindings::default()
            };
            if !call.encode(&bindings, &quad(0, 0, Color([0.; 4]), true)) {
                self.state().open.active = false;
                call.destroy(false);
                return false;
            }
            call.store(&call.reference_damage());
        }
        mode.record(&mut self.open.progress);
        if mode == Presentation::CONVERT {
            runtime::drawn(6, false);
        }
        true
    }

    fn reference_detach(&mut self, initialized: bool, handle: u32) {
        if initialized {
            order::restore(self);
            if self.state().open.active && self.call.output().uses(handle) {
                order::submit(self, 1);
            }
        }
    }
}

fn run(
    op: Operation,
    scenario: Scenario,
    count: i32,
    handles: [Handle; 4],
    reference: bool,
) -> Outcome {
    let back = Source {
        reference: SurfaceRef {
            handle: 8,
            surface_id: 0,
        },
        va: 4096,
        offset: 128,
        width: 320,
        height: 180,
        pitch: 1280,
        fmt: 0,
        len: 256000,
        bpp: 4,
        ..Source::default()
    };
    let mut src = back.clone();
    src.reference.handle = 7;
    src.va = 8192;
    if op == Operation::Half {
        src.fmt = 5;
        src.pitch *= 2;
        src.len *= 2;
        src.bpp = 8;
    }
    src.width -= u32::from(scenario == Mismatch);
    let damage = core::array::from_fn(|i| {
        let x = i as i32 * 4;
        Rect {
            x0: x,
            y0: x + 1,
            x1: x + 2,
            y1: x + 3,
        }
    });
    let call = Call {
        op,
        scenario,
        count,
        src,
        back,
        handles,
        events: RefCell::default(),
        damage: RefCell::new(damage),
        copied: RefCell::new([Rect::default(); 96]),
        draw: Cell::new([0; 1360]),
        active: Cell::new(false),
        draws: Cell::new(0),
        begin: Cell::new(false),
        failed: Cell::new(false),
        destroyed: Cell::new(false),
    };
    let handle = 8 + u32::from(scenario == WrongHandle);
    let initialized = scenario != Uninitialized;
    runtime::backend_ready(scenario != Dead);
    let mut displays = Displays::starting_at(0);
    if scenario != Unpaired {
        displays.pair(Pair {
            source: call.target(),
            scanout: call.scanout(),
        });
    }
    let mut open = Recording::default();
    open.target = call.target();
    open.active = scenario != Inactive;
    open.progress = Progress::with_usage(120, 2048, 3, 8);
    open.target.width += u32::from(scenario == Mismatch);
    let mut parked = Recording::default();
    let mut queue = Queue::empty(Slots::indices(0, 0, 0, -1));
    if scenario == Parked {
        parked.clone_from(&open);
        queue.slots.parked = 2;
        open.target.handle += 1;
    }
    if scenario == Clear {
        open.progress.draws = 0;
    }
    let mut jobs = Driver {
        call: &call,
        open,
        parked,
        queue,
        held: HeldClear {
            active: scenario == Deferred,
            handle: 5,
            generation: 0,
            color: [0.; 4],
        },
        cache: false,
        clear: scenario == Clear,
    };
    let before = draw_counts();
    let accepted = match op {
        Operation::Detach => {
            if reference {
                jobs.reference_detach(initialized, handle);
            } else {
                scanout::detach(&mut jobs, initialized, handle, || call.output());
            }
            displays.forget(handle);
            false
        }
        Operation::Tiles if reference => jobs.reference_tiles(initialized),
        Operation::Tiles => scanout::copy_tiles(
            &mut jobs,
            &call,
            initialized,
            count,
            || call.fields(),
            || call.scanout(),
        ),
        _ if reference => jobs.reference_present(&displays, initialized, handle),
        _ => scanout::present(&mut jobs, &call, &displays, initialized, handle, count),
    };
    let state = jobs.state();
    let after = draw_counts();
    Outcome {
        accepted,
        active: state.open.active,
        parked: state.parked.active,
        held: state.held.active,
        paired: displays.find(&call.target()).is_some(),
        dead: runtime::dead(),
        draws: after.0 - before.0,
        tris: after.1 - before.1,
        streams: state.open.progress.stream_bytes(),
        progress: (state.open.progress.draws, state.open.progress.ops),
        events: call.events.take(),
        damage: *call.copied.borrow(),
        draw: call.draw.get(),
    }
}

#[test]
fn scanout_sequences() {
    let _lock = BACKEND.lock().unwrap();
    let _saved = save_counters();
    let mut objects = [0_u8; 4];
    let handles = objects.each_mut().map(|p| Some(NonNull::from(p).cast()));
    for op in [
        Operation::Tiles,
        Operation::Bgra,
        Operation::Half,
        Operation::Detach,
    ] {
        for scenario in [
            Ready,
            Inactive,
            Uninitialized,
            Dead,
            Disabled,
            Unpaired,
            WrongHandle,
            Parked,
            Deferred,
            Clear,
            FailSubmit,
            FailBegin,
            FailCopy,
            FailRoom,
            FailPipeline,
            FailDraw,
            Stored,
            Mismatch,
        ] {
            for count in [-1, 0, 1, 96, 97] {
                let expected = run(op, scenario, count, handles, true);
                let actual = run(op, scenario, count, handles, false);
                assert_eq!(actual, expected, "{op:?}, {scenario:?}, count {count}");
                if op == Operation::Detach {
                    break;
                }
            }
        }
    }
}
