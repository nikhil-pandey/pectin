//! Wait, copy and replay on the single worker. Release the queue lock for
//! blocking operations and all client callbacks except notes.
#![forbid(unsafe_code)]

use super::ffi::{Engine, Guard, Software, WorkerId, now};
use super::{JOBS, Job, LATE_US, Status, kernel, key};
use crate::ffi::engine_samples::{Held, History, Snapshot};
use crate::kept::{NONE, RASL, START};

const AHEAD: usize = 6;
const SLICE_US: u32 = 50_000;
const GOOD: u32 = 600;

#[derive(Default)]
pub(super) struct Worker {
    history: History,
    software: Option<Software>,
    sets: Snapshot,
    at: u64,
    waiting: bool,
    unavailable: bool,
}

impl Worker {
    fn close(&mut self) {
        self.software = None;
        self.sets = Snapshot::default();
    }

    fn give(&mut self, k: &Held, hidden: bool, reset: bool) {
        if let Some(software) = &mut self.software {
            software.give(k, hidden, reset);
            self.at = k.number();
        }
    }

    fn follows(&self, k: &Held) -> bool {
        self.software.is_some()
            && k.number() == self.at.wrapping_add(1)
            && (!key(k) || k.matches(&self.sets))
    }

    fn replay(&mut self, engine: &Engine, k: &Held, hidden: bool) -> bool {
        self.close();
        let previous =
            if k.reset() || k.kind() == START || (key(k) && !self.history.last_matches(k)) {
                None
            } else {
                self.history.iter().next()
            };
        let first = previous.as_ref().unwrap_or(k);
        self.unavailable = false;
        if !key(first) {
            self.waiting = true;
            return false;
        }
        let Some(mut session) = engine.client.open(first) else {
            self.unavailable = true;
            self.waiting = true;
            engine.client.note(c"no software decoder", 0);
            return false;
        };
        self.sets = first.snapshot();
        let mut count = 0;
        if previous.is_some() {
            for sample in self.history.iter() {
                if engine.lock().closing {
                    break;
                }
                let flags = sample.flags();
                if flags.disposable
                    && flags.temporal.wrapping_add(1) >= sample.layers().unwrap_or(0)
                {
                    continue;
                }
                session.give(&sample, true, sample.address() == first.address());
                self.at = sample.number();
                count += 1;
            }
        }
        self.software = Some(session);
        engine.client.note(c"pictures decoded again", count);
        if previous.is_some() && engine.lock().closing {
            return false;
        }
        self.give(k, hidden, previous.is_none());
        true
    }

    fn feed_ahead(&mut self, engine: &Engine) {
        let mut ahead = [const { None }; AHEAD];
        let mut at = self.at;
        let mut n = 0;
        let q = engine.lock();
        if !q.closing {
            for i in 1..q.count.min(AHEAD + 1) {
                let Some(next) = &q.jobs[(q.head + q.finished + i) % JOBS] else {
                    break;
                };
                let Some(k) = &next.sample else { break };
                if !next.for_software(q.epoch) || k.layers().is_none() {
                    break;
                }
                if k.number() <= at {
                    continue;
                }
                if k.number() != at.wrapping_add(1)
                    || (k.reset() && !key(k))
                    || (key(k) && !k.matches(&self.sets))
                    || k.kind() == NONE
                {
                    break;
                }
                at = k.number();
                ahead[n] = Some((k.retain(), next.hidden));
                n += 1;
            }
        }
        drop(q);
        for (sample, hidden) in ahead.into_iter().flatten() {
            self.give(&sample, hidden, sample.reset());
        }
    }

    fn missing(&self, engine: &Engine) -> Status {
        if !self.unavailable {
            Status::NoReference
        } else if engine.lock().dead {
            Status::Dead
        } else {
            Status::Damaged
        }
    }

    fn software_one(&mut self, engine: &Engine, job: &mut Job) {
        let Some(k) = job.sample.as_ref().filter(|k| k.layers().is_some()) else {
            job.status = Status::Damaged;
            return;
        };
        if k.kind() == NONE {
            if self.software.is_some() && k.number() == self.at.wrapping_add(1) {
                self.at = k.number();
            }
            let broken = k.flags().broken;
            job.status = if broken {
                Status::Damaged
            } else {
                Status::Skipped
            };
            job.hole = broken && !self.waiting;
            return;
        }
        // Conceal one damaged sample in the middle. After a jump, wait for
        // the next key picture instead of inventing missing references.
        if key(k) {
            self.waiting = false;
        } else if k.reset() {
            self.waiting = true;
        }
        if self.waiting {
            job.status = self.missing(engine);
            return;
        }
        if self.software.is_none() || k.number() > self.at {
            if self.follows(k) {
                self.give(k, job.hidden, k.reset());
            } else if !self.replay(engine, k, job.hidden) {
                job.status = self.missing(engine);
                return;
            }
        }
        self.feed_ahead(engine);
        job.taken = self.software.as_mut().unwrap().take(k, &mut job.status);
        if job.status == Status::NoReference && k.kind() == RASL {
            job.status = Status::Leading;
        }
        if job.status == Status::Ok && job.taken.missing() && !job.hidden {
            job.status = if k.kind() == RASL {
                Status::Leading
            } else {
                Status::Skipped
            };
        }
        if job.status == Status::Damaged && !key(k) {
            job.hole = true;
            return;
        }
        if job.status == Status::Dead {
            job.status = Status::Damaged;
        }
        if matches!(job.status, Status::Damaged | Status::NoReference) {
            self.close();
            self.waiting = true;
        }
    }
}

impl Engine {
    fn hardware_one(&self, q: &mut Guard, worker: &mut Worker, job: &mut Job) {
        let Some(hw) = job.hardware.as_ref().filter(|hw| hw.epoch == q.epoch) else {
            return;
        };
        let id = q.session.id;
        let mut state = if q.dead {
            kernel::DEAD
        } else {
            kernel::PENDING
        };
        q.outside(|| {
            for _ in 0..LATE_US / SLICE_US {
                if state != kernel::PENDING {
                    break;
                }
                state = self.kernel.wait(id, hw.serial, SLICE_US);
            }
        });
        if state != kernel::DONE {
            q.dead |= matches!(state, kernel::TIMEOUT | kernel::DEAD);
            job.status = if q.dead {
                Status::Dead
            } else {
                Status::Damaged
            };
            q.epoch = q.epoch.wrapping_add(1);
            q.orphans = true;
            if !q.closing {
                let reason = if state == kernel::PENDING {
                    Status::TakenOver
                } else {
                    job.status
                };
                q.fall(&self.client, reason);
            }
            return;
        }
        if worker.software.is_none() {
            job.overlap = false;
        }
        if !job.hidden && !job.overlap && !q.closing {
            let frame = q.session.frame(hw.frame);
            job.taken = q.outside(|| {
                self.client
                    .take(&self.kernel, &frame, hw.format, &job.token)
            });
            q.session.put_frame(hw.frame, frame);
            if job.taken.missing() {
                job.status = Status::Damaged;
            }
        }
        q.busy[hw.stream] = false;
        for (i, uses) in q.uses.iter_mut().enumerate() {
            *uses -= hw.uses >> i & 1;
        }
        q.good = q.good.wrapping_add(1);
        if q.good >= GOOD && !q.forever {
            q.falls = 0;
        }
        let time = now();
        let cost = time.wrapping_sub(q.ready.max(hw.since));
        q.pace.took(cost.min(u64::from(u32::MAX)) as u32);
        q.ready = time;
        if !q.soft && !job.overlap && worker.software.is_some() {
            q.outside(|| worker.close());
        }
    }

    pub(super) fn finish_one(&self, q: &mut Guard) {
        let index = (q.head + q.finished) % JOBS;
        let mut job = q.jobs[index].take().unwrap();
        let mut worker = q.worker.take().unwrap();
        self.hardware_one(q, &mut worker, &mut job);
        if !q.closing && job.for_software(q.epoch) {
            q.outside(|| worker.software_one(self, &mut job));
        }
        if q.closing && job.taken.missing() {
            job.status = Status::Skipped;
        }
        if let Some(k) = job.sample.take() {
            q.bytes -= k.size();
            if job.hole || matches!(job.status, Status::Ok | Status::Skipped | Status::Leading) {
                worker.history.add(k);
            } else {
                worker.history.lose();
            }
        }
        q.jobs[index] = Some(job);
        q.worker = Some(worker);
        q.finished += 1;
        q.count -= 1;
        q.notify();
    }

    pub(super) fn emit_one(&self, q: &mut Guard) {
        let index = q.head;
        let job = q.jobs[index].take().unwrap();
        q.head = (index + 1) % JOBS;
        q.finished -= 1;
        q.outside(|| self.client.emit(job));
        q.ready = now();
        q.pending -= 1;
        q.notify();
    }

    pub(super) fn run(&self, id: WorkerId) {
        let mut q = self.lock();
        q.worker_id = Some(id);
        loop {
            if q.finished != 0 {
                self.emit_one(&mut q);
            } else if q.count != 0 {
                self.finish_one(&mut q);
            } else if q.closing {
                break;
            } else {
                q.wait();
            }
        }
        let mut worker = q.worker.take().unwrap();
        q.worker_id = None;
        drop(q);
        worker.close();
    }

    pub(super) fn progress(&self, q: &mut Guard) {
        if !q.on_worker() {
            q.wait();
        } else if q.count != 0 {
            self.finish_one(q);
        }
    }

    pub(super) fn settle(&self, q: &mut Guard) {
        if q.on_worker() {
            while q.finished != 0 || q.count != 0 {
                if q.finished != 0 {
                    self.emit_one(q);
                } else {
                    self.finish_one(q);
                }
            }
        } else {
            while q.pending != 0 {
                q.wait();
            }
        }
    }

    pub(super) fn finish(&self) {
        self.settle(&mut self.lock());
    }

    pub(super) fn destroy(&self) {
        let mut q = self.lock();
        q.closing = true;
        q.notify();
        self.settle(&mut q);
        while !q.on_worker() && q.references > 1 {
            q.wait();
        }
    }
}
