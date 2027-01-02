// SPDX-License-Identifier: MIT
//! Presentation and timing cases from tests/drivers/scanout_host_test.cpp at 0016faa2.
use super::super::stats::{
    ConversionEvent::*, ConversionState, CopyResult, CopyTiming, Counters, Presentation, observe,
};

fn initial() -> ConversionState {
    ConversionState {
        invalid: true,
        early_swap: false,
    }
}

#[test]
fn conversion_history() {
    let stats = Counters::default();
    let mut history = initial();
    history.update(&stats, Rejected);
    assert!(history.update(&stats, Acquire)); // cold even after a rejection
    history.update(&stats, Rejected);
    history.update(&stats, Rejected);
    assert!(!history.update(&stats, Acquire)); // neither buffer was written
    history.update(&stats, Copied);
    history.update(&stats, Rejected);
    assert!(history.update(&stats, Acquire)); // a rejection cannot undo an overwrite
    history.update(&stats, Copied);
    history.update(&stats, Failed);
    assert!(history.update(&stats, Acquire));
    history.update(&stats, Failed);
    history.update(&stats, Rejected);
    assert!(history.update(&stats, Acquire));
    history.update(&stats, Expired);
    history.update(&stats, Rejected);
    assert!(history.update(&stats, Acquire) && !history.update(&stats, Acquire));
    history.update(&stats, Superseded);
    assert!(!history.update(&stats, Acquire));
    let mut read = Presentation::default();
    stats.snapshot(&mut read);
    assert_eq!((read.rejected, read.copies), (6, 2));
    assert_eq!((read.failures, read.expired, read.superseded), (2, 1, 1));
}

#[test]
fn redraw_gives_way() {
    const DRAWN: u32 = 0;
    const FAILED: u32 = 1;
    const UNTOUCHED: u32 = 2;
    let stats = Counters::default();
    let mut history = initial();
    assert!(history.update(&stats, Acquire));
    history.finish(&stats, true, DRAWN);
    for i in 0..200 {
        assert!(!history.update(&stats, Acquire));
        history.finish(&stats, i % 7 != 0, UNTOUCHED);
    }
    let mut read = Presentation::default();
    assert!(!history.update(&stats, Acquire));
    stats.snapshot(&mut read);
    assert_eq!(read.failures, 0);
    history.finish(&stats, true, FAILED);
    assert!(history.update(&stats, Acquire));
    stats.snapshot(&mut read);
    assert_eq!(read.failures, 1);
    history.finish(&stats, false, DRAWN); // drawn into a buffer taken back by macOS
    assert!(history.update(&stats, Acquire));
    stats.snapshot(&mut read);
    assert_eq!(read.failures, 2);
}

#[test]
fn swap_timing() {
    let stats = Counters::default();
    let mut history = initial();
    history.update(&stats, Acquire);
    history.update(&stats, OtherHeld);
    history.update(&stats, Early);
    history.update(&stats, Early);
    history.update(&stats, Superseded);
    assert!(!history.update(&stats, Acquire));
    history.update(&stats, Superseded);
    for reason in [
        CopyResult::Done,
        CopyResult::Fault,
        CopyResult::InvalidTarget,
        CopyResult::NoSurface,
        CopyResult::Unsupported,
        CopyResult::NoConversion,
        CopyResult::Mapping,
    ] {
        stats.record(
            reason,
            2,
            3,
            CopyTiming {
                hardware_us: 7,
                buffers_us: 5,
            },
            25,
        );
    }
    let mut read = Presentation::default();
    stats.snapshot(&mut read);
    assert_eq!(
        (read.early, read.early_superseded, read.other_held),
        (2, 1, 1)
    );
    let r = &read.rejection;
    assert_eq!(
        (
            r.missing,
            r.invalid,
            r.unsupported,
            r.unconverted,
            r.mapping
        ),
        (1, 1, 1, 1, 1)
    );
    assert_eq!((r.hardware_us, r.buffers_us, r.resolve_us), (35, 25, 65));
    assert_eq!((r.present_us, r.acquire_us), (10, 15));
    history.reject_before_acquire(
        &stats,
        2,
        CopyTiming {
            hardware_us: 0,
            buffers_us: 3,
        },
        41,
    );
    stats.snapshot(&mut read);
    assert_eq!(
        (
            read.rejected,
            read.rejection.before_acquire,
            read.rejection.unconverted
        ),
        (1, 1, 2)
    );
    assert_eq!(
        (read.rejection.acquire_us, read.rejection.resolve_us),
        (15, 103)
    );
    assert!(!history.update(&stats, Acquire));
}

#[test]
fn observations() {
    let mut counters = (0, 0, 0);
    let update = |counts: &mut (u64, u64, u64), arm, observed| {
        counts.0 = observe(counts.0, &mut counts.1, &mut counts.2, arm, observed);
    };
    update(&mut counters, false, true); // no pending primary change
    update(&mut counters, true, false);
    update(&mut counters, false, true);
    update(&mut counters, false, true); // second poll of the same list
    assert_eq!(counters, (1, 1, 0));
    update(&mut counters, true, false);
    update(&mut counters, false, false); // elapsed without an observed latch
    update(&mut counters, true, false);
    update(&mut counters, true, false); // a mode change invalidates the outstanding work
    update(&mut counters, false, true);
    assert_eq!(counters, (4, 2, 2));
}
