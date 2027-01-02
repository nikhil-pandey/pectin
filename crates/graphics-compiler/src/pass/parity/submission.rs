//! Native short circuits for submission, splitting and final-job readback.
use super::check;
use crate::pass::{aspect_store, color_store};
use crate::resources::{self, Barrier, BoundDraw, Capacity, FinishStep, Job, Step, Store};

#[derive(Default, Clone, Debug, PartialEq)]
struct Trace {
    flags: u32,
    steps: Vec<u8>,
}

impl Trace {
    fn record(&mut self, step: u8) -> bool {
        assert!(self.steps.len() < 12);
        self.steps.push(step);
        self.flags & (1 << step) != 0
    }
}

fn submit(share: bool, trace: &mut Trace) -> bool {
    use Step::*;
    let mut call = |step: Step| trace.record(step as u8);
    if share {
        if !call(CanQueue) || !call(WaitInputs) {
            return false;
        }
        call(MakeRoom);
        if !call(Join) {
            return false;
        }
        call(Mark);
        call(TrackShared);
        return true;
    }
    call(FlushEarlier);
    if !call(WaitInputs) {
        return false;
    }
    call(Mark);
    if call(CanQueue) {
        call(MakeRoom);
        if !call(SubmitAsync) {
            call(Invalidate);
            return false;
        }
        return true;
    }
    let mut ok = call(SubmitSync);
    ok &= call(FinishCopies);
    call(if ok { Mark } else { Invalidate });
    ok
}

fn reference_split(prepare: bool, trace: &mut Trace) -> bool {
    use FinishStep::*;
    let mut call = |step: FinishStep| trace.record(step as u8);
    if !call(PreserveTargets) {
        return false;
    }
    if prepare {
        call(Drain);
        call(PrepareMirrors);
    }
    if !call(CopyShadows) || !call(Encode) || !call(Submit) {
        return false;
    }
    call(RecordSplit);
    call(InvalidateColors);
    call(InvalidateDepthStencil);
    call(ReleaseShadows);
    call(Restart)
}

fn reference_finish(mip: bool, trace: &mut Trace) -> bool {
    use FinishStep::*;
    let mut call = |step: FinishStep| trace.record(step as u8);
    if !call(CopyShadows) {
        return false;
    }
    let shared = !mip && call(TryShare);
    let ok = (shared || (call(Encode) && call(Submit))) && call(Visibility);
    if ok {
        call(InvalidateDepthStencil);
        call(PublishTime);
        call(CacheColors);
    }
    call(if ok { RecordFinal } else { RecordFailure });
    ok
}

pub(super) fn completion() {
    use FinishStep::*;
    for mask in 0..32 {
        let script = |steps: [FinishStep; 5]| {
            let mut trace = Trace::default();
            for (i, step) in steps.into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    trace.flags |= 1 << (step as u8);
                }
            }
            trace
        };
        let intermediate = script([PreserveTargets, CopyShadows, Encode, Submit, Restart]);
        let last = script([CopyShadows, TryShare, Encode, Submit, Visibility]);
        for enabled in [false, true] {
            let mut expected = intermediate.clone();
            let mut actual = intermediate.clone();
            let ok = reference_split(enabled, &mut expected);
            assert_eq!(
                resources::split(enabled, |step| actual.record(step as u8)),
                ok
            );
            assert_eq!(actual, expected);

            let mut actual = intermediate.clone();
            let mut call = |step: FinishStep| actual.record(step as u8);
            assert!(matches!(
                resources::barrier(true, 1, enabled, &mut call),
                Barrier::Failed
            ));
            assert!(matches!(
                resources::barrier(false, 0, enabled, &mut call),
                Barrier::Empty
            ));
            assert!(actual.steps.is_empty());
            let result = resources::barrier(false, 1, enabled, |step| actual.record(step as u8));
            assert!(matches!(
                (ok, result),
                (true, Barrier::Split) | (false, Barrier::Rejected)
            ));
            assert_eq!(actual, expected);

            let mut expected = last.clone();
            let mut actual = last.clone();
            assert_eq!(
                resources::finish(enabled, |step| actual.record(step as u8)),
                reference_finish(enabled, &mut expected)
            );
            assert_eq!(actual, expected);
        }
    }
    println!("Matched 64 split and 64 final job traces");
}

pub(super) fn store_actions() {
    for mask in 0..8 {
        let bound = mask & 1 != 0;
        let requested = mask & 2 != 0;
        let available = mask & 4 != 0;
        assert_eq!(
            aspect_store(requested, bound, available),
            !(requested && (!bound || available))
        );
        let message = if !bound {
            "store action for colour attachment 4294967295, which the pass does not have"
        } else if requested && !available {
            "colour attachment 4294967295: multisample resolve without a resolve texture"
        } else {
            ""
        };
        check(color_store(u32::MAX, bound, requested, available), message);
    }
}

pub(super) fn split() {
    let defaults = Job {
        targets: 1,
        samples: 0,
        layers: 0,
        jobs: 0,
        depth_stencil: false,
    };
    assert!(defaults.compact(false, false));
    assert!(!defaults.compact(false, true));
    assert!(defaults.compact(true, true));
    for layers in 0..=256 {
        for flags in 0..4 {
            for buffers in 61..=65 {
                for shadows in 31..=33 {
                    let c = Capacity {
                        buffers,
                        shadows,
                        transient_depth: flags & 1 != 0,
                        transient_stencil: flags & 2 != 0,
                    };
                    let budget = 64 - u32::from(c.transient_depth) - u32::from(c.transient_stencil);
                    let room = c.room(layers);
                    assert_eq!(room.resources_full, buffers > budget || shadows > 32);
                    assert_eq!(
                        room.indirect,
                        64 * 1024 + if layers > 1 { layers * 256 } else { 0 }
                    );
                }
            }
        }
    }
    for flags in 0..32 {
        let store = flags & 3;
        let scratch = (flags >> 2) & 3;
        let same = flags & 16 != 0;
        let depth = flags & 1 != 0;
        let stencil = flags & 2 != 0;
        let mut invalidate = 0;
        for i in 0..2 {
            if store & (1 << i) != 0
                && scratch & (1 << i) == 0
                && (i == 0 || store & 1 == 0 || !same)
            {
                invalidate |= 1 << i;
            }
        }
        assert_eq!(
            resources::invalidate_aspects(store, scratch, same),
            invalidate
        );
        assert_eq!(
            resources::split_aspects(depth, stencil, same),
            u8::from(depth) + 2 * u8::from(stencil && !(depth && same))
        );
    }
}

// WindowServer scissors and fixed-position draws at 4303980.
fn bounds() {
    let edges = [0, 1, 15, 16, 17, u32::MAX];
    let mut clips = 0;
    let mut shapes = 0;
    for i in 0..1296 {
        let x = edges[i % 6];
        let y = edges[i / 6 % 6];
        let right = edges[i / 36 % 6];
        let bottom = edges[i / 216];
        let clip = x < right
            && y < bottom
            && right <= 16
            && bottom <= 16
            && (x != 0 || y != 0 || right < 16 || bottom < 16);
        assert_eq!(resources::partial_clip(16, 16, x, y, right, bottom), clip);
        clips += 1;
    }
    for flags in 0..256u32 {
        for primitive in 0..6 {
            for (i, vertices) in [0, 2, 3, 4, 192, 193].into_iter().enumerate() {
                let d = BoundDraw {
                    viewport: [flags & 1, flags & 2, 640 + (flags & 4), 480 + (flags & 8)]
                        .map(|v| v as f32),
                    width: 640,
                    height: 480,
                    vertices,
                    stride: 48 + (flags & 16),
                    instances: 1 + (flags & 32),
                    primitive,
                    index_type: if flags & 64 != 0 { 2 } else { i as u8 % 2 },
                    offset: flags & 128 != 0,
                };
                let fixed =
                    flags == 0 && matches!(primitive, 3 | 4) && (3..=192).contains(&vertices);
                assert_eq!(d.fixed(), fixed);
                shapes += 1;
            }
        }
    }
    println!("Matched {clips} scissor and {shapes} fixed-position draw decisions");
}

pub(super) fn submission() {
    bounds();
    for i in 0..4096 {
        let mut expected = Trace {
            flags: i >> 1,
            ..Trace::default()
        };
        let mut actual = expected.clone();
        let before = submit(i & 1 != 0, &mut expected);
        assert_eq!(
            resources::submit(i & 1 != 0, |step| actual.record(step as u8)),
            before
        );
        assert_eq!(actual, expected);
    }
    for mask in 0..65536 {
        let s = Store {
            job: Job {
                targets: 1 + (mask & 1),
                samples: 1 + (mask & 2),
                layers: 1 + (mask & 4),
                jobs: 1 + (mask & 8),
                depth_stencil: mask & 16 != 0,
            },
            handle: 7,
            offset: mask & 32,
            stride: 256,
            width: 64 + (mask & 1024),
            height: 48 + (mask & 2048),
            pass_width: 64 + (mask & 64),
            pass_height: 48 + (mask & 128),
            output_handle: 7 + (mask & 256),
            output_pitch: 256 + (mask & 512),
            output_width: 64,
            output_height: 48,
            store: mask & 4096 == 0,
            load: mask & 8192 == 0,
            resolve: mask & 16384 != 0,
            raster: mask & 32768 == 0,
        };
        assert_eq!(s.partial(), mask == 0);
        let server = mask & 32 != 0;
        let disabled = mask & 64 != 0;
        assert_eq!(
            s.job.compact(server, disabled),
            server || (!disabled && mask & 23 == 0)
        );
        let root = mask & 256 != 0;
        let failed = mask & 512 != 0;
        assert_eq!(
            s.job.keep_mip(root, failed, s.resolve),
            root && !failed && mask & 31 == 0 && !s.resolve
        );
        let draws = (mask >> 5) & 127;
        assert_eq!(
            s.job.can_bound(
                draws,
                8192 + u32::from(mask & 4096 != 0),
                8192 + u32::from(mask & 8192 != 0),
                mask & 16384 == 0
            ),
            mask & (31 | 4096 | 8192 | 16384) == 0 && draws != 0 && draws <= 64
        );
        let queued = mask & 32 != 0;
        let marked = mask & 64 != 0;
        let sid = mask & 128;
        let target = if mask & 512 != 0 { sid } else { 0 };
        let tracked = !marked || (sid != 0 && sid == target && s.handle == s.output_handle);
        assert_eq!(
            s.job
                .queues(queued, marked, sid, s.output_handle, target, s.handle),
            queued && tracked && mask & 31 == 0
        );
    }
    println!("Matched 4096 submission traces and 65536 queue and damage records");
}
