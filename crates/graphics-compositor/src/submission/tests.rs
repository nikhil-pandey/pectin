//! Queue and GPU retry workload from tests/graphics/submission_parity.c at d3a24cc5.
use super::{Closing, Recovery, Slots, dispatch, visit};
use core::cell::RefCell;

#[test]
fn closing_batch() {
    for bits in 0..32 {
        let closing = || Closing {
            draws: bits & 1,
            clear: bits & 2 != 0,
            held: bits & 4 != 0,
            forcing: bits & 8 != 0,
            target: bits & 16 != 0,
        };
        assert_eq!(closing().can_hold(), bits == 0b10010);
        assert_eq!(closing().empty(), bits & 3 == 0);
    }
}

#[test]
fn dispatch_order_and_receipts() {
    for receipt in [0, 1, 0x1_0000_0022, u64::MAX] {
        for (encoded, ready) in [(false, false), (true, false), (false, true), (true, true)] {
            let trace = RefCell::new(([0; 8], 0_usize));
            let note = |event| {
                let (trace, count) = &mut *trace.borrow_mut();
                assert!(*count < trace.len() - 1);
                trace[*count] = event;
                *count += 1;
            };
            dispatch(
                || {
                    note(b'E');
                    encoded.then_some(())
                },
                || note(b'D'),
                |_| {
                    note(b'W');
                    ready.then_some(())
                },
                |_, _| {
                    note(b'S');
                    (receipt, false)
                },
                |_, _, actual, _| {
                    assert_ne!(actual, 0);
                    assert_eq!(actual, receipt);
                    note(b'P');
                },
                |route| note(if route.is_none() { b'O' } else { b'F' }),
            );
            let expected = match (encoded, ready, receipt) {
                (false, _, _) => "EDO",
                (true, false, _) => "EDW",
                (true, true, 0) => "EDWSF",
                (true, true, _) => "EDWSP",
            };
            let (trace, count) = trace.into_inner();
            assert_eq!(&trace[..count], expected.as_bytes());
        }
    }
}

#[test]
fn wait_order() {
    for start in 0..=24 {
        let mut visited = [0; 24];
        let context = visited.as_ptr();
        let mut count = 0;
        visit(start, |slot| {
            assert_eq!(visited.as_ptr(), context);
            assert!(count < 24);
            visited[count] = slot;
            count += 1;
        });
        assert_eq!(count, 24);
        for (i, slot) in visited.into_iter().enumerate() {
            assert_eq!(slot, (start + i as i32) % 24);
        }
    }
}

#[test]
fn rotation_skips_the_parked_slot() {
    let fields = |s: Slots| [s.current, s.next, s.last, s.parked];
    for current in 0..24 {
        for next in 0..24 {
            // Scan forward in queue order for the first usable successor.
            let successor = |parked| {
                (1..=24)
                    .map(|i| (next + i) % 24)
                    .find(|&slot| slot != parked)
                    .unwrap()
            };
            for parked in -1..24 {
                let state = Slots {
                    current,
                    next,
                    last: 9,
                    parked,
                };
                assert_eq!(
                    fields(state.submitted()),
                    [next, successor(parked), current, parked]
                );
                if parked < 0 {
                    assert_eq!(fields(state.park()), [next, successor(current), 9, current]);
                } else {
                    assert_eq!(fields(state.restore()), [parked, current, 9, -1]);
                }
            }
        }
    }
}

#[test]
fn failure_recovery() {
    const SECOND: u64 = 1_000_000_000;
    const RESET: u64 = 10 * SECOND;
    // First three failures have no delay. Repeated pauses cap at one minute.
    let pauses = [0, 0, 0, 1, 2, 4, 8, 16, 32, 60];
    for gap in [0, 1, RESET - 1, RESET, RESET + 1, u64::MAX] {
        let mut state = Recovery {
            last_failure: 0,
            next_pause: SECOND,
            delay: 0,
            failures: 0,
        };
        for index in 0..128 {
            let now = state.last_failure.wrapping_add(gap);
            state = state.failed(now);
            let streak = if gap > RESET { 0 } else { index };
            assert_eq!(state.last_failure, now);
            assert_eq!(state.failures, (streak + 1).min(3) as u32);
            assert_eq!(state.delay, pauses[streak.min(9)] * SECOND);
            assert_eq!(
                state.next_pause,
                pauses[(streak + 1).min(9)].max(1) * SECOND
            );
            state.last_failure = state.last_failure.wrapping_add(state.delay);
        }
    }
}

impl Slots {
    pub(crate) fn indices(current: i32, next: i32, last: i32, parked: i32) -> Self {
        Self {
            current,
            next,
            last,
            parked,
        }
    }
}

impl Recovery {
    pub(crate) fn fresh() -> Self {
        Self {
            last_failure: 0,
            next_pause: 1_000_000_000,
            delay: 0,
            failures: 0,
        }
    }

    pub(crate) fn pause_state(&self) -> (u64, u32) {
        (self.next_pause, self.failures)
    }
}
