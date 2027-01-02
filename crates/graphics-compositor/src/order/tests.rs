//! Submission and clear sequencing from order_parity.c at fafb5ff3.
use super::{Clear, HeldClear, Jobs, Queue, Recording, State, Target};
use crate::runtime::tests::BACKEND;
use crate::submission::Slots;
use core::cell::Cell;
use core::ffi::CStr;
use std::vec::Vec;

pub(crate) const LARGE: Target = Target {
    handle: 7,
    va: 128,
    offset: 32,
    width: 1024,
    height: 1024,
    pitch: 4096,
    format: 0,
    alpha_offset: 0,
    alpha_pitch: 0,
};
pub(crate) const SMALL: Target = Target {
    handle: 9,
    va: 144,
    offset: 16,
    width: 32,
    height: 64,
    pitch: 128,
    format: 0,
    alpha_offset: 0,
    alpha_pitch: 0,
};

pub(crate) struct Driver {
    pub(crate) open: Recording,
    pub(crate) parked: Recording,
    pub(crate) queue: Queue,
    held: HeldClear,
    cache: bool,
    clear: bool,
    parked_clear: bool,
    color: [f32; 4],
    flags: u32,
    events: Vec<u8>,
    time: Cell<u64>,
    elapsed: Cell<u64>,
}

impl Driver {
    pub(crate) fn new(flags: u32) -> Self {
        let mut open = Recording::default();
        open.active = flags & 1 != 0;
        open.target = SMALL;
        open.before = 123;
        open.progress.draws = (flags >> 1) & 1;
        let mut parked = Recording::default();
        parked.active = flags & 4 != 0;
        parked.target = LARGE;
        parked.before = 451;
        parked.progress.draws = 1;
        let mut queue = Queue::empty(Slots::indices(2, 3, 1, if parked.active { 0 } else { -1 }));
        queue.pending[1] = flags & 1024 != 0;
        *queue.sequence(1) = 44;
        Self {
            open,
            parked,
            queue,
            held: HeldClear {
                generation: 11,
                handle: 7,
                active: flags & 16 != 0,
                color: [0.; 4],
            },
            cache: flags & 32 != 0,
            clear: flags & 8 != 0,
            parked_clear: false,
            color: [-0., 0.25, 1., 1.],
            flags,
            events: Vec::new(),
            time: Cell::new(0),
            elapsed: Cell::new(0),
        }
    }

    fn note(&mut self, event: u8) {
        assert!(self.events.len() < 96);
        self.events.push(event);
    }

    // Original mfws.c control flow. The two paths share only the scripted
    // effects of device operations, including loss of a parked job.
    fn reference_restore(&mut self) {
        if !self.parked.active {
            return;
        }
        if self.open.active {
            self.reference_submit(0);
        }
        if self.parked.active {
            self.copy_job(true);
            self.parked.active = false;
            let slots = self.queue.slots;
            self.queue.slots = Slots::indices(slots.parked, slots.current, slots.last, -1);
        }
    }

    fn reference_replay(&mut self) {
        if self.held.active {
            self.held.active = false;
            if self.open.active {
                self.reference_submit(2);
            }
            if self.begin_clear() {
                self.reference_submit(2);
            }
        }
    }

    fn reference_submit(&mut self, mode: u32) -> bool {
        let wait = mode == 1 || (!self.asynchronous() && matches!(mode, 3 | 4));
        if wait || mode == 3 {
            self.reference_restore();
        }
        if mode != 0 {
            self.reference_replay();
        }
        let empty = self.open.progress.draws == 0;
        if self.open.active
            && empty
            && self.clear
            && !self.held.active
            && mode == 0
            && self.open.target.handle != 0
            && !self.off(c"clearfold")
        {
            self.held = HeldClear {
                handle: self.open.target.handle,
                generation: self.open.before,
                active: true,
                color: self.color,
            };
            self.open.active = false;
            self.cache = false;
            self.save_clear();
            return false;
        }
        let work = self.open.active || (wait && self.queue.pending[1]);
        let start = if work { self.clock() } else { 0 };
        if self.open.active {
            self.open.active = false;
            let used = self.cache;
            self.cache = false;
            self.finish(empty && !self.clear, used);
        }
        if wait {
            self.wait();
        }
        if work {
            self.elapsed(self.clock() - start);
        }
        work
    }

    fn reference(&mut self, request: u32, handle: u32) -> u64 {
        if request <= 4 {
            return self.reference_submit(request) as u64;
        }
        self.reference_restore();
        if request == 5 {
            let mut work = self.reference_submit(0);
            if self.held.active && self.held.handle == handle {
                self.reference_replay();
                work = true;
            }
            work |= self.open.active || self.queue.pending[1];
            self.wait();
            return work as u64;
        }
        if self.open.active && !self.held.active && self.asynchronous() {
            self.reference_submit(0);
            if !self.held.active && self.queue.pending[1] {
                return *self.queue.sequence(1);
            }
        }
        0
    }
}

impl Jobs for Driver {
    fn state(&mut self) -> State<'_> {
        State {
            open: &mut self.open,
            parked: &mut self.parked,
            queue: &mut self.queue,
            held: &mut self.held,
            cache: &mut self.cache,
            clear: self.clear.then_some(self.color),
        }
    }
    fn asynchronous(&self) -> bool {
        self.flags & 64 != 0
    }
    fn off(&self, word: &CStr) -> bool {
        word == c"clearfold" && self.flags & 512 != 0
    }
    fn copy_job(&mut self, restoring: bool) {
        if restoring {
            self.note(b'R');
            self.open.clone_from(&self.parked);
            self.clear = self.parked_clear;
        } else {
            self.note(b'P');
            self.parked.clone_from(&self.open);
            self.parked_clear = self.clear;
        }
    }
    fn save_clear(&mut self) {
        self.note(b'H');
    }
    fn begin_clear(&mut self) -> bool {
        self.note(b'B');
        assert!(!self.held.active && !self.open.active);
        if self.flags & 128 != 0 {
            return false;
        }
        self.open.active = true;
        self.open.progress.draws = 0;
        self.open.target.handle = self.held.handle;
        self.open.before = self.held.generation;
        self.color = self.held.color;
        self.clear = true;
        true
    }
    fn finish(&mut self, discard: bool, used_cache: bool) {
        assert!(!self.open.active && !self.cache);
        self.note(if discard {
            b'D'
        } else if used_cache {
            b'C'
        } else {
            b'S'
        });
        if !discard && self.flags & 256 != 0 {
            self.parked.active = false;
            self.queue.slots.parked = -1;
        }
        if !discard && self.asynchronous() {
            self.queue.pending[1] = true;
            *self.queue.sequence(1) += 1;
        }
    }
    fn wait(&mut self) {
        self.note(b'W');
        self.queue.pending[1] = false;
    }
    fn clock(&self) -> u64 {
        self.time.set(self.time.get() + 17);
        self.time.get()
    }
    fn elapsed(&self, ns: u64) {
        self.elapsed.set(self.elapsed.get() + ns);
    }
}

#[test]
fn submissions() {
    let _lock = BACKEND.lock().unwrap();
    for flags in 0..4096 {
        let handle = if flags & 2048 != 0 { 7 } else { 9 };
        for request in 0..=6 {
            let mut reference = Driver::new(flags);
            let expected = reference.reference(request, handle);
            let mut jobs = Driver::new(flags);
            let result = match request {
                5 => super::flush_for(&mut jobs, |held| held.needed(0, true, &[handle])) as u64,
                6 => super::nowait(&mut jobs),
                _ => super::submit(&mut jobs, request) as u64,
            };
            assert_eq!(result, expected, "flags {flags}, request {request}");
            assert_eq!(jobs.events, reference.events);
            assert_eq!(jobs.time, reference.time);
            assert_eq!(jobs.elapsed, reference.elapsed);
            assert_eq!(jobs.open.active, reference.open.active);
            assert_eq!(jobs.parked.active, reference.parked.active);
            assert_eq!(jobs.cache, reference.cache);
            assert_eq!(jobs.queue.pending[1], reference.queue.pending[1]);
            assert_eq!(jobs.queue.slots, reference.queue.slots);
            assert_eq!(jobs.held.active, reference.held.active);
            assert_eq!(jobs.held.handle, reference.held.handle);
            assert_eq!(jobs.held.generation, reference.held.generation);
            assert_eq!(
                jobs.held.color.map(f32::to_bits),
                reference.held.color.map(f32::to_bits)
            );
        }
    }
    let mut jobs = Driver::new(1 | 8);
    assert!(matches!(super::clear(&mut jobs, &SMALL), Clear::Replace));
    assert!(matches!(super::clear(&mut jobs, &LARGE), Clear::Reject));
    assert!(!super::take(&mut jobs, &SMALL, false));
    jobs.color = [0.; 4];
    assert!(super::take(&mut jobs, &SMALL, false));
    assert!(!jobs.open.active);
    assert!(matches!(super::clear(&mut jobs, &LARGE), Clear::Begin));
}
