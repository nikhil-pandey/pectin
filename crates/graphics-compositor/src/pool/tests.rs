//! Pool and shared AIR passes from pool_parity.c at fafb5ff3.
use super::{Displays, Pool, Raster, Receipt, Scanout, Source, Target, order, runtime};
use crate::display::Pair;
use crate::flight::Queue;
use crate::order::{Jobs, State};
use crate::receipt_ffi::deliver_checked;
use crate::recording::Recording;
use crate::runtime::tests::{BACKEND, fused, restore_backend};
use crate::schedule::HeldClear;
use crate::storage;
use crate::submission::Slots;
use core::cell::{Cell, RefCell};
use core::ffi::CStr;
use core::sync::atomic::{AtomicU64, Ordering::Acquire};
use std::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Begin,
    Join,
    Others,
}

#[derive(Default, Debug, PartialEq)]
struct Outcome {
    before: u64,
    hash: u64,
    fused: u64,
    published: [u64; 13],
    attempts: u32,
    accepted: bool,
    active: bool,
    aside: bool,
    deferred: bool,
    dead: bool,
    pending: bool,
    slot: i32,
    format: u32,
    separate: bool,
    alpha_offset: u32,
    twin: u32,
    paired: bool,
    bbox: bool,
    covered: bool,
    cleared: bool,
    target: u32,
    parts: usize,
    last_receipt: bool,
    streams: (u32, u32),
    draws: u32,
    ops: u32,
    color: [u32; 4],
    events: Vec<u8>,
}

struct Script {
    flags: u32,
    displays: Displays,
    held_dst: Target,
    receipts: [AtomicU64; 13],
    result: RefCell<Outcome>,
    waited: Cell<Option<i32>>,
    expected_active: Cell<Option<bool>>,
    clear: Cell<Option<[f32; 4]>>,
}

impl Script {
    fn note(&self, event: u8) {
        let mut result = self.result.borrow_mut();
        assert!(result.events.len() < 64);
        result.events.push(event);
    }

    fn receipt(&self, index: usize) -> Receipt {
        Receipt::new(self.receipts[index].as_ptr()).unwrap()
    }

    fn expect_active(&self, active: bool) {
        if let Some(previous) = self.expected_active.replace(Some(active)) {
            assert_eq!(previous, active);
        }
    }

    fn attach(&self) -> Option<u32> {
        self.expect_active(true);
        self.note(b'A');
        let mut result = self.result.borrow_mut();
        let rejects = (self.flags >> 3) & 3;
        result.attempts += 1;
        (result.attempts > rejects).then_some(3)
    }
}

struct Destination<'a> {
    script: &'a Script,
    target: &'a Target,
    same_clear: bool,
}

impl Pool for Destination<'_> {
    fn target(&self) -> Target {
        self.target.clone()
    }
    fn source(&self, _: &Target) -> Source {
        Source {
            generation: 91,
            surface: 4,
            same_clear: self.same_clear,
        }
    }
    fn wait(&self, slot: i32) {
        assert!(self.script.waited.replace(Some(slot)).is_none());
        self.script.note(b'0' + slot as u8);
        if self.script.flags & 2 != 0 {
            runtime::backend_ready(false);
        }
    }
    fn create(
        &self,
        _: &Target,
        raster: Raster,
        twin: Option<&Scanout>,
        clear: Option<&[f32; 4]>,
    ) -> bool {
        self.script.expect_active(false);
        assert!(!runtime::dead());
        self.script.note(b'B');
        let mut result = self.script.result.borrow_mut();
        result.format = raster.format;
        result.separate = raster.separate_alpha;
        result.alpha_offset = raster.alpha_offset;
        result.twin = twin.map_or(0, |display| display.client.handle);
        result.cleared = clear.is_some();
        self.script.clear.set(clear.copied());
        if let Some(color) = clear {
            result.color = color.map(f32::to_bits);
        }
        self.script.flags & 4 == 0
    }
    fn configure(&self, paired: bool, bbox: bool, tile_cover: bool) {
        self.script.note(b'F');
        let mut result = self.script.result.borrow_mut();
        result.paired = paired;
        result.bbox = bbox;
        result.covered = tile_cover;
    }
    fn destroy(&self, fault: Option<&CStr>) {
        self.script.expect_active(false);
        if let Some(reason) = fault {
            assert_eq!(reason, c"job begin failed");
        }
        self.script.note(if fault.is_some() { b'X' } else { b'D' });
    }
}

struct Driver<'a> {
    script: &'a Script,
    reference: bool,
    open: Recording,
    parked: Recording,
    queue: Queue,
    held: HeldClear,
    cache: bool,
}

impl Jobs for Driver<'_> {
    fn state(&mut self) -> State<'_> {
        // Pool callbacks cannot alias the controller's mutable state. Apply
        // the wait and check the callback preconditions at the next borrow,
        // before the controller can read or change either field.
        if let Some(slot) = self.script.waited.take() {
            assert_eq!(slot, self.queue.slots.current);
            self.queue.pending[slot as usize] = false;
        }
        if let Some(active) = self.script.expected_active.take() {
            assert_eq!(self.open.active, active);
        }
        State {
            open: &mut self.open,
            parked: &mut self.parked,
            queue: &mut self.queue,
            held: &mut self.held,
            cache: &mut self.cache,
            clear: self.script.clear.get(),
        }
    }
    fn asynchronous(&self) -> bool {
        self.script.flags & 1 == 0
    }
    fn off(&self, name: &CStr) -> bool {
        if name == c"onepass" {
            self.script.note(b'O');
            self.script.flags & 8 != 0
        } else if name == c"tilecover" {
            self.script.note(b'T');
            self.script.flags & 16 != 0
        } else {
            false
        }
    }
    fn copy_job(&mut self, restoring: bool) {
        assert!(restoring);
        self.script.note(b'R');
        self.open.clone_from(&self.parked);
        self.script.clear.set(None);
    }
    fn save_clear(&mut self) {
        panic!("unexpected deferred clear")
    }
    fn begin_clear(&mut self) -> bool {
        assert!(!self.held.active);
        self.script.note(b'H');
        let dst = Destination {
            script: self.script,
            target: &self.script.held_dst,
            same_clear: false,
        };
        // Take the held color before reentering the controller, as in the native caller.
        let color = Some(self.held.color);
        if self.reference {
            self.reference_begin(&dst, color)
        } else {
            super::begin(self, &dst, &dst.script.displays, dst.target(), color)
        }
    }
    fn finish(&mut self, discard: bool, used: bool) {
        assert!(!self.open.active && !discard && !used);
        self.script.note(b'S');
        let index = self.queue.slots.current;
        self.open
            .publish(|address| deliver_checked(address, 100 + index as u64, &self.script.receipts));
        if self.asynchronous() {
            self.queue.pending[index as usize] = true;
            self.queue.slots = self.queue.slots.submitted();
        }
    }
    fn wait(&mut self) {
        self.script.note(b'W');
        self.queue.pending.fill(false);
    }
    fn clock(&self) -> u64 {
        0
    }
    fn elapsed(&self, ns: u64) {
        assert_eq!(ns, 0);
    }
}

impl Driver<'_> {
    // The original begin, join and submit-others paths share the lower-level
    // scheduler and recording operations with the production controller.
    fn reference_begin(&mut self, dst: &Destination<'_>, mut clear: Option<[f32; 4]>) -> bool {
        let target = dst.target();
        let pass = self
            .held
            .begin(target.handle, 91, dst.same_clear, clear.is_none());
        if pass.fold {
            clear = Some(self.held.color);
        } else if pass.submit {
            order::replay(self);
        }
        dst.wait(self.state().queue.slots.current);
        if runtime::dead() {
            return false;
        }
        let alpha = if target.format == 8 {
            target.alpha_offset
        } else {
            0
        };
        let raster = storage::raster(target.format, target.offset, alpha);
        let twin = if raster.twin && target.handle != 0 && !self.off(c"onepass") {
            self.script.displays.find(&target)
        } else {
            None
        };
        if !dst.create(&target, raster, twin, clear.as_ref()) {
            dst.destroy(Some(c"job begin failed"));
            return false;
        }
        dst.configure(
            twin.is_some(),
            clear.is_none(),
            clear.is_none() && !self.off(c"tilecover"),
        );
        self.state().open.begin(target, 4, pass.generation);
        true
    }

    fn reference_join(&mut self, initialized: bool, dst: &Destination<'_>) -> bool {
        if !initialized || runtime::dead() {
            return false;
        }
        order::restore(self);
        if !self.open.can_share(dst.target, self.held.active, true)
            || self.script.attach().is_none()
        {
            order::submit(self, 3);
            if runtime::dead() || !self.reference_begin(dst, None) {
                return false;
            }
            if self.script.attach().is_none() {
                self.state().open.active = false;
                dst.destroy(None);
                return false;
            }
        }
        let receipt = self.script.receipt(12);
        self.state().open.add(receipt, 3);
        true
    }

    fn reference_others(&mut self, dst: &Destination<'_>) {
        order::restore(self);
        if !self.open.can_share(dst.target, self.held.active, false) {
            order::submit(self, 3);
        }
    }

    fn snapshot(&mut self, accepted: bool) -> Outcome {
        let before = fused();
        let reference = self.reference;
        let state = self.state();
        let pending = if reference {
            runtime::end_encoding(crate::schedule::status(
                &state.queue.pending,
                state.open.active,
                state.parked.active,
                state.held.active,
                runtime::dead(),
            ))
        } else {
            runtime::end_encoding(state.status())
        };
        let mut result = self.script.result.take();
        result.accepted = accepted;
        result.pending = pending;
        result.fused = fused() - before;
        result.active = self.open.active;
        result.aside = self.parked.active;
        result.deferred = self.held.active;
        result.dead = runtime::dead();
        result.slot = self.queue.slots.current;
        result.before = self.open.before;
        result.hash = self.open.hash;
        result.target = self.open.target.handle;
        result.streams = self.open.progress.stream_bytes();
        result.draws = self.open.progress.draws;
        result.ops = self.open.progress.ops;
        let parts = self.open.parts();
        assert!(parts.len() <= 12);
        result.parts = parts.len();
        result.last_receipt = parts.last() == Some(&Some(self.script.receipt(12)));
        result.published = self
            .script
            .receipts
            .each_ref()
            .map(|value| value.load(Acquire));
        result
    }
}

fn run(op: Operation, flags: u32, reference: bool) -> Outcome {
    let starting = op == Operation::Begin;
    let format = if starting {
        [0, 5, 8, 16][(flags >> 10) as usize]
    } else {
        0
    };
    let target = Target {
        handle: 7,
        va: 8192,
        offset: 64,
        width: 128,
        height: 64,
        pitch: 1024,
        format,
        alpha_offset: if format == 8 { 65536 } else { 0 },
        alpha_pitch: if format == 8 { 128 } else { 0 },
    };
    let mut displays = Displays::starting_at(0);
    let mut held_dst = target.clone();
    let previous = (flags >> 6) & 3;
    if starting {
        if flags & 32 != 0 {
            let mut scanout = Scanout::default();
            scanout.client.handle = 41;
            displays.pair(Pair {
                source: target.clone(),
                scanout,
            });
        }
        if previous == 2 {
            held_dst.va += 1;
        }
        if previous == 3 {
            held_dst.handle += 1;
        }
    }
    let held = HeldClear {
        generation: if starting && flags & 256 != 0 { 0 } else { 77 },
        handle: held_dst.handle,
        active: if starting {
            previous != 0
        } else {
            flags & 128 != 0
        },
        color: [-0., 0.5, 1., 1.],
    };
    let script = Script {
        flags,
        displays,
        held_dst,
        receipts: Default::default(),
        result: RefCell::default(),
        waited: Cell::new(None),
        expected_active: Cell::new(None),
        clear: Cell::new(None),
    };
    let dst = Destination {
        script: &script,
        target: &target,
        same_clear: held.active && target == script.held_dst,
    };
    let mut jobs = Driver {
        script: &script,
        reference,
        open: Recording::default(),
        parked: Recording::default(),
        queue: Queue::empty(Slots::indices(3, 4, 1, -1)),
        held,
        cache: false,
    };
    runtime::backend_ready(true);
    let accepted = if starting {
        let clear = (flags & 512 != 0).then_some([0.25, 0.75, -0., 1.]);
        if reference {
            jobs.reference_begin(&dst, clear)
        } else {
            super::begin(&mut jobs, &dst, &script.displays, target.clone(), clear)
        }
    } else {
        let initialized = flags & 32 == 0;
        runtime::backend_ready(flags & 64 == 0);
        if flags & 256 != 0 {
            jobs.open.active = true;
            jobs.open.target = target.clone();
            jobs.open.target.va += u32::from(flags & 512 != 0);
            if flags & 1024 != 0 {
                for index in 0..12 {
                    jobs.open.add(script.receipt(index), 0);
                }
            }
            jobs.open.progress = crate::draw_plan::Progress::with_usage(0, 0, 1, 0);
        }
        if flags & 2048 != 0 {
            jobs.parked.active = true;
            jobs.parked.target = target.clone();
            jobs.parked.progress.draws = 2;
            jobs.queue.slots.parked = 2;
        }
        if op == Operation::Join {
            if reference {
                jobs.reference_join(initialized, &dst)
            } else {
                super::join(
                    &mut jobs,
                    &dst,
                    &script.displays,
                    initialized,
                    Some(script.receipt(12)),
                    || script.attach(),
                )
            }
        } else {
            if initialized {
                if reference {
                    jobs.reference_others(&dst);
                } else {
                    super::submit_others(&mut jobs, &dst);
                }
            }
            false
        }
    };
    jobs.snapshot(accepted)
}

#[test]
fn pooled_job_and_shared_pass_sequences() {
    let _lock = BACKEND.lock().unwrap();
    let original = fused();
    for op in [Operation::Begin, Operation::Join, Operation::Others] {
        for flags in 0..4096 {
            let expected = run(op, flags, true);
            let actual = run(op, flags, false);
            assert_eq!(actual, expected, "{op:?}, flags {flags}");
        }
    }
    restore_backend(original);
}
