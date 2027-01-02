//! Pipeline and cache lifetimes from mfcs.c at 585ce2e.
use crate::compiler::pipeline::{self, Cache, Create, Key};
use crate::compiler::variant::{Stage, Variant};
use core::cell::RefCell;

pub(super) fn creation() {
    use Create::*;
    let check = |ready, fail: Option<Create>, success, expected: &[Create]| {
        let mut events = Vec::new();
        let ok = pipeline::create(ready, |step| {
            assert!(events.len() < 12);
            let ok = Some(&step) != fail.as_ref();
            events.push(step);
            ok
        });
        assert_eq!(ok, success);
        assert_eq!(events, expected);
    };
    let success = [Dump, Allocate, Translate, IsKernel, Scan, PrintShader, Log];
    check(true, None, true, &success);
    check(
        true,
        Some(Scan),
        true,
        &[Dump, Allocate, Translate, IsKernel, Scan, Log],
    );
    check(
        true,
        Some(IsKernel),
        false,
        &[
            Dump,
            Allocate,
            Translate,
            IsKernel,
            WrongStage,
            ReleaseShader,
            Free,
        ],
    );
    check(
        true,
        Some(Translate),
        false,
        &[Dump, Allocate, Translate, Free],
    );
    check(true, Some(Allocate), false, &success[..2]);
    check(false, Some(NoBackend), false, &[NoBackend]);
}

#[derive(PartialEq, Debug)]
enum Event {
    Request(Cache),
    Prepare,
    Destroy,
    Free,
}

fn request(
    failed: &Key,
    compiled: &Key,
    fail: Option<Event>,
    success: bool,
    expected: &[Event],
) -> usize {
    let mut entries = [(failed, false), (compiled, true)].into_iter();
    let events = RefCell::new(Vec::new());
    let record = |event| {
        let mut trace = events.borrow_mut();
        assert!(trace.len() < 12);
        let ok = Some(&event) != fail.as_ref();
        trace.push(event);
        ok
    };
    let ok = pipeline::request(
        &[0; 560],
        2,
        || entries.next(),
        |step, serial| {
            assert_eq!(serial, if matches!(step, Cache::Insert) { 3 } else { 0 });
            record(Event::Request(step))
        },
        || {
            Variant::unit().prepare(|step| {
                assert!(matches!(step.stage, Stage::Workgroup));
                record(Event::Prepare)
            })
        },
    );
    assert_eq!(ok, success);
    assert_eq!(events.into_inner(), expected);
    2 - entries.len()
}

pub(super) fn variant_cache() {
    use Cache::*;
    use Event::*;
    let mut failed = [0; 560];
    let mut compiled = [0; 560];
    for byte in 0..failed.len() {
        failed[byte] = 1;
        assert_eq!(request(&failed, &compiled, None, true, &[]), 2);
        failed[byte] = 0;
    }
    assert_eq!(
        request(&failed, &compiled, None, false, &[Request(PreviousFailure)]),
        1
    );

    failed[0] = 1;
    compiled[0] = 1;
    let miss = |fail, ok, expected: &[Event]| {
        request(&failed, &compiled, Some(fail), ok, expected);
    };
    miss(Request(Insert), false, &[Request(Insert)]);
    miss(
        Request(Lower),
        false,
        &[Request(Insert), Request(Lower), Request(Discard)],
    );
    miss(
        Prepare,
        false,
        &[Request(Insert), Request(Lower), Prepare, Request(Discard)],
    );
    miss(
        Request(HasShared),
        true,
        &[
            Request(Insert),
            Request(Lower),
            Prepare,
            Request(HasShared),
            Request(Compile),
        ],
    );
    miss(
        Request(Compile),
        false,
        &[
            Request(Insert),
            Request(Lower),
            Prepare,
            Request(HasShared),
            Request(Pack),
            Request(Compile),
        ],
    );

    let mut entries = [(&failed, (), false), (&compiled, (), true)].into_iter();
    let events = RefCell::new(Vec::new());
    pipeline::release(
        || entries.next(),
        |()| events.borrow_mut().push(Destroy),
        |_| events.borrow_mut().push(Free),
    );
    assert_eq!(events.into_inner(), [Free, Destroy, Free]);
}
