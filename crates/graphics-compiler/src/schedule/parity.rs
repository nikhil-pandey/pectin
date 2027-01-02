//! Expected decisions from the locked branches in mfcs.c at 4b26902,
//! the callback order at b5613de and vertex completion at dd1370e.
use super::*;
use core::cell::Cell;

const TRANSLATIONS: [Translation; 5] = [
    Translation::Done,
    Translation::Pending,
    Translation::Queued,
    Translation::Running,
    Translation::Failed,
];
const VARIANTS: [Variant; 4] = [
    Variant::Queued,
    Variant::Compiling,
    Variant::Done,
    Variant::Missing,
];

fn decisions() {
    use Action::*;
    use Request::*;
    for flags in 0..4 {
        let destroyed = flags & 1 != 0;
        let ok = flags & 2 != 0;
        for state in TRANSLATIONS {
            let pending = state == Translation::Pending;
            let queued = state == Translation::Queued;
            let status = match state {
                Translation::Done => Ready,
                Translation::Failed => Failed,
                _ => Wait,
            };
            let action = |request| state.action(request, destroyed);
            assert_eq!(action(Poll), if pending { Queue } else { status });
            assert_eq!(action(Draw), if pending || queued { Run } else { status });
            let worker = if destroyed { Reset } else { Run };
            assert_eq!(action(Worker), if queued { worker } else { Ignore });
            assert_eq!(action(Cancel), if queued { Reset } else { Ignore });
            assert_eq!(
                action(Enqueue),
                if pending && !destroyed { Queue } else { Ignore }
            );
        }
        for state in VARIANTS {
            let queued = state == Variant::Queued;
            let missing = state == Variant::Missing;
            let complete = state == Variant::Done;
            let result = if ok { Ready } else { Failed };
            let poll = if missing {
                Queue
            } else if complete {
                result
            } else {
                Wait
            };
            let take = if missing {
                Create
            } else if queued {
                Run
            } else {
                Ignore
            };
            let draw = if state == Variant::Compiling {
                Wait
            } else if complete {
                Ready
            } else {
                take
            };
            let action = |request| state.action(request, ok, destroyed);
            assert_eq!(action(Poll), poll);
            assert_eq!(action(Draw), draw);
            assert_eq!(action(Predict), take);
            let worker = if destroyed { Release } else { Run };
            assert_eq!(action(Worker), if queued { worker } else { Ignore });
            assert_eq!(action(Cancel), if queued { Forget } else { Ignore });
        }
    }
    for setting in -1..=17 {
        for limit in 0..=16 {
            for cpus in -1..=8 {
                let configured = (1..=16).contains(&setting);
                let expected = if configured {
                    setting as u32
                } else if limit != 0 {
                    limit
                } else if cpus < 1 {
                    2
                } else {
                    cpus.min(4) as u32
                };
                let mut queries = 0;
                assert_eq!(
                    thread_limit(setting, limit, || {
                        queries += 1;
                        cpus
                    }),
                    expected
                );
                assert_eq!(queries, i32::from(!configured && limit == 0));
            }
        }
    }
    crate::schedule_ffi::parity::drains();
}

fn translation_steps() {
    use TranslationStep::*;
    for flags in 0..8 {
        let configured = flags & 1 != 0;
        let translated = flags & 2 != 0;
        let predicted = flags & 4 != 0;
        let mut expected = vec![(Translate, translated)];
        if !translated {
            expected.push((Discard, true));
        } else if !configured {
            expected.push((FindFields, true));
        }
        expected.push((
            if translated {
                PublishSuccess
            } else {
                PublishFailure
            },
            true,
        ));
        if translated && !configured {
            expected.push((Predict, predicted));
            if predicted {
                expected.push((CompilePrediction, true));
            }
        }
        let mut steps = expected.into_iter();
        run_translation(configured, |step| {
            let (next, reply) = steps.next().unwrap();
            assert_eq!(step, next);
            reply
        });
        assert!(steps.next().is_none());
    }

    for state in TRANSLATIONS {
        for ok in [false, true] {
            let result = if ok {
                Translation::Done
            } else {
                Translation::Failed
            };
            let mut expected = match state {
                Translation::Queued | Translation::Pending => vec![(Action::Run, result)],
                Translation::Running => {
                    vec![(Action::Wait, Translation::Running), (Action::Wait, result)]
                }
                _ => vec![],
            }
            .into_iter();
            let ready = state == Translation::Done || (state != Translation::Failed && ok);
            assert_eq!(
                ensure_translated(state, |step| {
                    let (next, reply) = expected.next().unwrap();
                    assert_eq!(step, next);
                    reply
                }),
                ready
            );
            assert!(expected.next().is_none());
        }
    }
}

fn variant_steps() {
    use VariantStep::*;
    for request in [Request::Draw, Request::Predict, Request::Worker] {
        let draw = request == Request::Draw;
        let worker = request == Request::Worker;
        for state in VARIANTS {
            let missing = state == Variant::Missing;
            if worker && missing {
                continue;
            }
            for flags in 0..16 {
                let destroyed = flags & 1 != 0;
                let allocated = flags & 2 != 0;
                let ok = flags & 4 != 0;
                let wake = flags & 8 != 0;
                let released = worker && destroyed;
                let oom = missing && !allocated;
                let compile = (missing && allocated) || (state == Variant::Queued && !released);
                let mut expected = Vec::new();
                if missing {
                    expected.push((Create, allocated));
                }
                if state == Variant::Queued {
                    expected.push((if released { Release } else { TakeOver }, true));
                }
                if compile {
                    expected.extend([(Unlock, true), (Compile, true)]);
                    if draw {
                        expected.push((Relock, true));
                    }
                } else if state == Variant::Compiling && draw {
                    expected.push((BeginWait, true));
                    if wake {
                        expected.push((Wait, false));
                    }
                    expected.extend([(Wait, true), (EndWait, true)]);
                }
                if draw && !oom {
                    expected.push((CheckResult, ok));
                }
                if draw || !compile {
                    expected.push((Unlock, true));
                }
                if draw && oom {
                    expected.push((OutOfMemory, false));
                }
                assert!(expected.len() <= 8);
                let mut steps = expected.into_iter();
                let ready = schedule_variant(state, request, destroyed, |step| {
                    let (next, reply) = steps.next().unwrap();
                    assert_eq!(step, next);
                    reply
                });
                assert_eq!(ready, draw && !oom && ok);
                assert!(steps.next().is_none());
            }
        }
    }
}

fn draw_poll() {
    use PollStep::*;
    for state in TRANSLATIONS {
        for result in [Action::Ready, Action::Failed, Action::Wait, Action::Queue] {
            for flags in 0..4 {
                let missing = flags & 1 != 0;
                let no_workers = flags & 2 != 0;
                let mut expected = Vec::new();
                let done = state == Translation::Done;
                if done {
                    expected.push(None);
                }
                let ready = if state == Translation::Failed {
                    -1
                } else if done && result != Action::Queue {
                    i32::from(result == Action::Ready) - i32::from(result == Action::Failed)
                } else {
                    if state == Translation::Pending {
                        expected.push(Some(QueueTranslation));
                    }
                    if done {
                        expected.push(Some(StillMissing));
                        if missing {
                            expected.push(Some(QueueVariant));
                        }
                    }
                    expected.push(Some(NoWorkers));
                    i32::from(no_workers)
                };
                let seen = Cell::new(0);
                let check = |step| {
                    assert_eq!(expected[seen.get()], step);
                    seen.set(seen.get() + 1);
                };
                let actual = draw_ready(
                    state,
                    || {
                        check(None);
                        result
                    },
                    |step| {
                        check(Some(step));
                        match step {
                            StillMissing => missing,
                            NoWorkers => no_workers,
                            _ => true,
                        }
                    },
                );
                assert_eq!(actual, ready);
                assert_eq!(seen.get(), expected.len());
            }
        }
    }
}

fn vertex_finish() {
    use VertexStep::*;
    for flags in 0..128 {
        let started = flags & 1 != 0;
        let vertex = flags & 2 != 0;
        let fragment = flags & 4 != 0;
        let coordinate = flags & 8 != 0;
        let inputs_match = flags & 16 != 0;
        let lender = flags & 32 != 0;
        let ok = flags & 64 != 0;
        let mut expected = Vec::new();
        if started && vertex && fragment {
            expected.push(InputsMatch);
        }
        let parallel = started && vertex && fragment && inputs_match;
        if started && !parallel {
            expected.push(DropVertex);
            if fragment && vertex {
                expected.push(ReportMismatch);
            }
        }
        let mut result = VertexResult::Failed;
        if !fragment || !coordinate {
            if parallel {
                expected.push(DropVertex);
            }
            expected.extend([DropCoordinate, FreeSource]);
            if fragment {
                expected.push(DropPipeline);
            }
        } else {
            expected.extend([FindLender, StartTimer]);
            if lender {
                if parallel {
                    expected.push(DropVertex);
                }
                expected.extend([DropCoordinate, FreeSource, Borrow]);
                if ok {
                    result = VertexResult::Borrowed;
                }
            } else if parallel {
                expected.extend([FreeSource, Finish]);
                if ok {
                    result = VertexResult::Parallel;
                }
            } else {
                expected.push(Compile);
                if ok {
                    result = VertexResult::Serial;
                }
            }
        }
        let mut steps = Vec::new();
        let actual = finish_vertex(started, vertex, fragment, coordinate, |step| {
            assert!(steps.len() < 12);
            steps.push(step);
            match step {
                InputsMatch => inputs_match,
                FindLender => lender,
                _ => ok,
            }
        });
        assert_eq!(actual, result);
        assert_eq!(steps, expected);
    }
}

pub(crate) fn lifetime() {
    use ReferenceEvent::*;
    for owners in 1..=16 {
        for jobs in 0..=16 {
            for early in 0..=jobs {
                let mut refs = References::default().update(Create);
                for _ in 1..owners {
                    refs = refs.update(Share);
                }
                for _ in 0..jobs {
                    refs = refs.update(Queue);
                }
                assert_eq!(
                    (refs.creators, refs.total, refs.destroyed),
                    (owners, owners + jobs, false)
                );
                for _ in 0..early {
                    refs = refs.update(Release);
                }
                for remaining in (1..=owners).rev() {
                    refs = refs.update(Close);
                    assert_eq!(
                        (refs.creators, refs.destroyed),
                        (remaining - 1, remaining == 1)
                    );
                    assert_eq!(refs.total, remaining + jobs - early);
                    refs = refs.update(Release);
                }
                for index in early..jobs {
                    assert!(refs.destroyed);
                    assert_eq!(refs.total, jobs - index);
                    refs = refs.update(Release);
                }
                assert_eq!((refs.total, refs.creators, refs.destroyed), (0, 0, true));
            }
        }
    }
}

pub(crate) fn scheduling() {
    vertex_finish();
    decisions();
    translation_steps();
    variant_steps();
    draw_poll();
}
