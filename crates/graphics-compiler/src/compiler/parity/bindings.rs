//! Dispatch preparation, resource handoff and completion traces.
use crate::compiler::dispatch::{Buffer, Dispatch, Driver, Outcome, bind_units};
use crate::compiler::{
    BufferAction, Preparation, RunResult, Submission, SubmitStep, Usage, WorkgroupBox, pipeline,
    run,
};
use crate::shadow::JobView;
use core::cell::{Cell, RefCell};

#[derive(Default)]
struct Preflight {
    drains: u32,
    buffers: u32,
    textures: u32,
    boxes: u32,
    fail_at: u32,
    pending: bool,
}

impl Preflight {
    fn step(&mut self, usage: &Usage, step: Preparation, index: u32, read_only: bool) -> bool {
        match step {
            Preparation::Drain => {
                assert_eq!((self.buffers, self.textures, self.boxes), (0, 0, 0));
                self.drains += 1;
            }
            Preparation::Buffer => {
                assert_eq!((self.textures, self.boxes), (0, 0));
                assert!(index == self.buffers && index < 31);
                assert_eq!(
                    read_only,
                    usage.buf_used_mask & !usage.buf_write_mask & (1 << index) != 0
                );
                self.buffers += 1;
            }
            Preparation::Texture => {
                assert_eq!((self.buffers, self.boxes), (31, 0));
                assert!(index == self.textures && index < 16);
                assert_eq!(
                    read_only,
                    usage.tex_read_mask & !usage.tex_write_mask & (1 << index) != 0
                );
                self.textures += 1;
            }
            Preparation::Compile => {
                assert_eq!(index, self.boxes);
                assert_eq!(self.textures, if self.pending { 16 } else { 0 });
                self.boxes += 1;
                return index != self.fail_at;
            }
        }
        true
    }
}

pub(super) fn preparation() {
    for i in 0..4096u32 {
        let boxes = 1 + ((i >> 2) & 7);
        let queued = i & 2 != 0;
        let mut trace = Preflight {
            pending: i & 1 != 0,
            fail_at: (i >> 5) & 15,
            ..Preflight::default()
        };
        let usage = Usage {
            buf_used_mask: i.wrapping_mul(2246822519),
            buf_write_mask: (i >> 1).wrapping_mul(2654435761),
            tex_read_mask: i * 89,
            tex_write_mask: (i >> 1) * 433,
            retile_ok: i & 512 != 0,
            coarsen_ok: i & 1024 != 0,
            has_subgroup: i & 2048 != 0,
            ..Usage::default()
        };
        let ok = usage.prepare(trace.pending, queued, boxes, |step, index, read| {
            trace.step(&usage, step, index, read)
        });
        assert_eq!(ok, trace.fail_at >= boxes);
        assert_eq!(trace.boxes, if ok { boxes } else { trace.fail_at + 1 });
        assert_eq!(trace.drains, u32::from(trace.pending && !queued));
        assert_eq!(trace.buffers, if trace.pending { 31 } else { 0 });
        assert_eq!(trace.textures, if trace.pending { 16 } else { 0 });
        let wide = usage.retile_ok || (usage.coarsen_ok && !usage.has_subgroup);
        let props = pipeline::properties(Some(&usage), 0, 0, 0, 0);
        assert_eq!(props.advertised, if wide { 1024 } else { 256 });
        assert_eq!(
            props.capacity,
            if usage.retile_ok || usage.coarsen_ok {
                1024
            } else {
                256
            }
        );
    }
    println!("PASS 4096 compute preparation traces");
}

#[derive(Default)]
struct Completion {
    fail_at: u32,
    calls: u32,
    events: Vec<u32>,
    recorded: RunResult,
}

impl Completion {
    fn record(&mut self, step: u8, index: u32, total: RunResult) {
        assert!(self.events.len() < 72 && index < 16);
        self.events.push(16 * u32::from(step) + index);
        if step == SubmitStep::Record as u8 {
            self.recorded = total;
        }
    }

    fn next_box(&mut self, index: u32) -> RunResult {
        assert!(index == self.calls && index < 8);
        self.calls += 1;
        self.record(255, index, RunResult::default());
        RunResult {
            us: u64::from(100 + index),
            slices: 2,
            us_per_wg: (3 + index) as f32,
            peak_us: (8 + index) as f32,
            ok: u32::from(index != self.fail_at),
        }
    }

    fn finish(submission: Submission, fail_at: u32) -> (bool, Self) {
        let trace = RefCell::new(Self {
            fail_at,
            ..Self::default()
        });
        let ok = submission.finish(
            |index| trace.borrow_mut().next_box(index),
            |step, index, total| trace.borrow_mut().record(step as u8, index, total),
        );
        (ok, trace.into_inner())
    }

    // Schedule two slices, with the final group taking the expected time
    // per group plus the 80 microsecond submission overhead.
    fn schedule(&mut self, index: u32) -> RunResult {
        let expected = self.next_box(index);
        let first = (20000.0 / expected.us_per_wg) as u32;
        let region = WorkgroupBox {
            groups: [first + 1, 1, 1],
            ..WorkgroupBox::default()
        };
        let actual = run(
            region,
            [1; 3],
            false,
            expected.us_per_wg,
            expected.peak_us,
            |slice| {
                let last = 80 + expected.us_per_wg as u64;
                (expected.ok != 0).then_some(if slice.not_last != 0 {
                    expected.us - last
                } else {
                    last
                })
            },
        );
        assert_eq!(index + 1, self.calls);
        assert_eq!(actual.ok, expected.ok);
        assert_eq!(actual.us, expected.us);
        assert_eq!(actual.slices, expected.slices);
        assert_eq!(actual.us_per_wg, expected.us_per_wg);
        assert_eq!(actual.peak_us, expected.peak_us);
        actual
    }
}

pub(super) fn completion() {
    use SubmitStep::*;
    for i in 0..8192u32 {
        let ready = i & 1 != 0;
        let logging = i & 2 != 0;
        let boxes = 1 + ((i >> 2) & 7);
        let shadows = (i >> 5) % 17;
        let writes = i.wrapping_mul(2654435761) & 0xffff;
        let used = writes | (i >> 2);
        let fail_at = (i >> 9) & 15;
        let (ok, trace) = Completion::finish(
            Submission {
                ready,
                boxes,
                shadows,
                writes,
                log_textures: logging.then_some(used),
            },
            fail_at,
        );
        assert_eq!(ok, ready && fail_at >= boxes);
        let mut events = trace.events.into_iter();
        if ready {
            assert_eq!(events.next(), Some(16 * Begin as u32));
            let runs = if ok { boxes } else { fail_at + 1 };
            for j in 0..runs {
                assert_eq!(events.next(), Some(16 * 255 + j));
            }
            assert_eq!(events.next(), Some(16 * Record as u32));
            let result = trace.recorded;
            assert_eq!(result.ok, u32::from(ok));
            assert_eq!(result.slices, 2 * runs);
            assert_eq!(result.us, u64::from(100 * runs + runs * (runs - 1) / 2));
            assert_eq!(result.us_per_wg, (2 + runs) as f32);
            assert_eq!(result.peak_us, (7 + runs) as f32);
        }
        for j in 0..shadows {
            assert_eq!(events.next(), Some(16 * ReleaseShadow as u32 + j));
        }
        assert_eq!(events.next(), Some(16 * FreeBuffers as u32));
        if ok {
            for j in 0..16 {
                if writes & (1 << j) != 0 {
                    assert_eq!(events.next(), Some(16 * Invalidate as u32 + j));
                }
            }
            if logging {
                assert_eq!(events.next(), Some(16 * LogDispatch as u32));
                for j in 0..16 {
                    if used & (1 << j) != 0 {
                        assert_eq!(events.next(), Some(16 * LogTexture as u32 + j));
                    }
                }
            }
        } else {
            assert_eq!(events.next(), Some(16 * LogError as u32));
        }
        assert_eq!(events.next(), None);
    }
    println!("PASS 8192 compute completion traces");
}

// The first two units share a base-level copy. Only the third needs
// the complete mip chain, as in mfcs_dispatch at 203d427.
pub(super) fn dispatch() {
    for i in 0..3 {
        let preparation = RefCell::new(Preflight {
            fail_at: if i == 0 { 1 } else { 2 },
            ..Preflight::default()
        });
        let completion = RefCell::new(Completion {
            fail_at: 2,
            ..Completion::default()
        });
        let fail_acquire = i == 1;
        let bound = Cell::new(0);
        let storage = Cell::new(0);
        let used = Cell::new(false);
        let units = Cell::new(0);
        let driver = Driver {
            prepare: &mut |step, index, read| {
                preparation
                    .borrow_mut()
                    .step(&Usage::default(), step, index, read)
            },
            params: &|mask| {
                assert_eq!(preparation.borrow().boxes, 2);
                assert_eq!(mask, 0x8003);
                (3, ())
            },
            buffer: &|(), index| {
                assert_eq!(index, if bound.get() == 0 { 1 } else { 30 });
                if index == 1 {
                    Buffer {
                        client: true,
                        offset: 9,
                        size: 88,
                        bytes: 0,
                    }
                } else {
                    Buffer {
                        client: false,
                        offset: 0,
                        size: 0,
                        bytes: 15,
                    }
                }
            },
            bind_buffer: &|(), index, b| {
                if bound.get() == 0 {
                    assert!(matches!(b.action, BufferAction::Client));
                    assert_eq!((index, b.offset, b.size), (1, 9, 88));
                } else {
                    assert!(matches!(b.action, BufferAction::Copy));
                    assert_eq!((index, b.offset, b.size), (30, 4608, 15));
                }
                bound.set(bound.get() + 1);
            },
            bind_storage: &|(), index| {
                assert_eq!(bound.get(), 2);
                assert_eq!(index, if storage.get() == 0 { 0 } else { 15 });
                storage.set(storage.get() + 1);
            },
            bind_used: &|()| {
                assert_eq!(storage.get(), 2);
                assert!(!used.replace(true));
                true
            },
            bind_units: &|(), count, mask, shadows| {
                bind_units(
                    count,
                    shadows,
                    |unit| {
                        assert!(used.get());
                        assert_eq!((unit, mask), (units.get(), 0x8003));
                        Some((
                            JobView {
                                handle: 5,
                                levels: 4,
                                ..JobView::default()
                            },
                            unit == 2,
                            (),
                        ))
                    },
                    |unit, slot, acquire, levels, ()| {
                        assert_eq!(unit, units.get());
                        assert_eq!(slot, u32::from(unit == 2));
                        assert_eq!(acquire, unit != 1);
                        assert_eq!(levels, if unit == 2 { 4 } else { 1 });
                        units.set(units.get() + 1);
                        !(unit == 2 && fail_acquire)
                    },
                )
            },
            publish: &|(), read_only, count| {
                assert_eq!(units.get(), 3);
                assert_eq!(count, if fail_acquire { 0 } else { 3 });
                assert_eq!(read_only, (1u64 << 30) | (1u64 << 47));
                false
            },
            run_box: &|index| completion.borrow_mut().schedule(index),
            finish: &|step, index, total| completion.borrow_mut().record(step as u8, index, total),
        };
        let result = Dispatch {
            usage: Usage {
                tex_query_mask: 2,
                tex_write_mask: 1,
                tex_read_mask: 0x8001,
                ..Usage::default()
            },
            buffers: 0x40000002,
            reads_addresses: true,
            boxes: 2,
        }
        .run(false, false, driver);
        let events = completion.into_inner().events;
        if i == 0 {
            assert!(matches!(result, Outcome::NoVariant));
            assert_eq!(bound.get(), 0);
            assert!(events.is_empty());
            continue;
        }
        assert!(matches!(
            (fail_acquire, result),
            (true, Outcome::Failed) | (false, Outcome::Complete)
        ));
        let (_, expected) = Completion::finish(
            Submission {
                ready: !fail_acquire,
                boxes: 2,
                shadows: if fail_acquire { 1 } else { 2 },
                writes: 1,
                log_textures: None,
            },
            2,
        );
        assert_eq!(events, expected.events);
    }
}
