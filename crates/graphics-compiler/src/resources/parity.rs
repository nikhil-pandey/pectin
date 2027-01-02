//! Render wrapper and pool selection at 6396074, retirement at 212bf17.
use super::{Access, Pools, retirement};
use crate::pass_ffi::parity::{Wrapper, input_waits};
use core::cell::RefCell;

fn reference_pick(p: &Pools, compact: bool, limit: u32) -> Option<u32> {
    let mut empty = None;
    let mut idle = None;
    let mut pools = 0;
    for i in 0..16 {
        let bit = 1 << i;
        pools += u32::from(p.allocated & bit != 0);
        if p.busy & bit != 0 {
            continue;
        }
        if p.allocated & bit == 0 {
            empty.get_or_insert(i);
        } else if (p.compact & bit != 0) == compact {
            return Some(i);
        } else {
            idle = Some(i);
        }
    }
    if empty.is_some() && (idle.is_none() || pools <= limit) {
        empty
    } else {
        idle
    }
}

pub(crate) fn bindings() {
    for mask in 0..=u16::MAX {
        for variant in 0..4 {
            let p = Pools {
                allocated: mask,
                compact: if variant & 1 != 0 {
                    mask.wrapping_mul(313)
                } else {
                    0
                },
                busy: if variant & 2 != 0 {
                    mask & mask.wrapping_mul(11)
                } else {
                    0
                },
            };
            for compact in [false, true] {
                for limit in [3, 15] {
                    assert_eq!(p.pick(compact, limit), reference_pick(&p, compact, limit));
                }
            }
        }
    }
    for bits in 0..4096u32 {
        let defaults = Wrapper {
            no_sync: bits & 2 != 0,
            no_post_sync: bits & 4 != 0,
            ..Wrapper::default()
        };
        let mut bo = [
            Wrapper {
                handle: 4,
                offset: 8,
                shared_read: true,
                size: u32::MAX,
                ..defaults
            },
            Wrapper {
                handle: 4,
                offset: 16,
                surface_id: 7,
                shared_read: bits & 1 != 0,
                size: 17,
                ..defaults
            },
            Wrapper {
                handle: 6,
                offset: 16,
                surface_id: 9,
                size: 4096,
                ..defaults
            },
        ];
        let a = Access {
            handle: 4 + ((bits >> 3) & 3),
            offset: ((bits >> 5) & 3) * 8,
            surface_id: if bits & 128 == 0 {
                0
            } else if bits & 256 != 0 {
                7
            } else {
                9
            },
            shared_read: bits & 512 != 0,
        };
        let count = bits as usize % 4;
        let no_sync = bits & 1024 != 0;
        let no_post = bits & 2048 != 0;
        let size = [0, 1, 17, 4096, u32::MAX][bits as usize % 5];
        let mut conflict = false;
        let mut index = None;
        let mut expected = bo;
        for (i, b) in expected[..count].iter_mut().enumerate() {
            if b.handle != a.handle && !(a.surface_id != 0 && a.surface_id == b.surface_id) {
                continue;
            }
            if !(a.surface_id == 0
                && a.shared_read
                && b.shared_read
                && a.offset != 0
                && b.offset == a.offset)
            {
                conflict = true;
            }
            if b.handle != a.handle || b.offset != a.offset {
                continue;
            }
            index = Some(i as u32);
            b.shared_read &= a.shared_read;
            b.no_sync &= no_sync;
            b.no_post_sync &= no_post;
            if size != 0 && size != u32::MAX && (b.size == u32::MAX || size > b.size) {
                b.size = size;
            }
        }
        assert_eq!(a.conflicts(Wrapper::bindings(&bo[..count])), conflict);
        assert_eq!(
            Wrapper::merge(&mut bo[..count], a, size, no_sync, no_post),
            index
        );
        assert_eq!(bo, expected);
    }
}

pub(crate) fn retire() {
    use retirement::Step::*;
    let receipts = [0, 1, u64::MAX - 1, u64::MAX];
    let mut traces = 0;
    for initial in receipts {
        for published in receipts {
            for flags in 0..16 {
                let copied = flags & 1 != 0;
                let rendered = flags & 2 != 0;
                let fault = flags >> 2;
                let receipt = if initial != 0 { initial } else { published };
                let accepted = receipt != 0 && receipt != u64::MAX;
                let ok = accepted && copied && rendered;
                let mut expected = vec![ClearFault, FinishCopies, LoadReceipt];
                if initial == 0 {
                    expected.extend([SubmitShared, LoadReceipt]);
                }
                if accepted {
                    expected.push(FinishRender);
                }
                expected.push(MarkStore);
                if !ok {
                    expected.extend([InvalidateTargets, ReadFault, FailTicket]);
                }
                expected.push(Dequeue);

                let mut steps = Vec::new();
                let mut current = initial;
                let mut sequence = 0;
                let mut mark = 0;
                let mut failure = 0;
                let result = retirement::retire(|step, value| {
                    assert!(steps.len() < 12);
                    steps.push(step);
                    match steps.last().unwrap() {
                        FinishCopies => return u64::from(copied),
                        LoadReceipt => return current,
                        SubmitShared => current = published,
                        FinishRender => {
                            sequence = value;
                            return u64::from(rendered);
                        }
                        MarkStore => mark = value,
                        ReadFault => return fault,
                        FailTicket => failure = value,
                        _ => {}
                    }
                    0
                });
                assert_eq!(result, if receipt != 0 { receipt } else { u64::MAX });
                assert!(steps.into_iter().eq(expected));
                assert_eq!(mark, u64::from(ok));
                assert_eq!(sequence, if accepted { receipt } else { 0 });
                assert_eq!(
                    failure,
                    if ok {
                        0
                    } else if fault != 0 {
                        fault
                    } else {
                        4
                    }
                );
                traces += 1;
            }
        }
    }
    println!("Matched {traces} retirement traces and shared receipt queries");
}

pub(crate) fn waits() {
    let pending: [Wrapper; 15] = core::array::from_fn(|i| Wrapper {
        handle: 1 + i as u32 % 4,
        offset: 64,
        shared_read: i & 4 != 0,
        surface_id: if i % 3 != 0 { 0 } else { 8 },
        ..Wrapper::default()
    });
    let mut cases = 0;
    for n in 0..=pending.len() as u32 {
        for bits in 0..128 {
            let handle = bits & 7;
            let sid = if bits & 8 != 0 {
                8 + ((bits >> 4) & 1)
            } else {
                0
            };
            let access = Access {
                handle,
                offset: if bits & 32 != 0 { 64 } else { 0 },
                surface_id: sid,
                shared_read: bits & 64 != 0,
            };
            let events = RefCell::new(Vec::new());
            let record = |event| {
                let mut events = events.borrow_mut();
                assert!(events.len() < 64);
                events.push(event);
            };
            let output = |index: u32| {
                record(100 + index);
                if index.is_multiple_of(4) { 9 } else { 0 }
            };
            let conflict = |index: u32, a: Access| {
                record(200 + index);
                a.conflicts(Wrapper::bindings(core::slice::from_ref(
                    &pending[index as usize],
                )))
            };
            if handle != 0 || sid != 0 {
                for i in (1..=n).rev() {
                    if (sid != 0 && sid == output(i - 1)) || conflict(i - 1, access) {
                        for _ in 0..i {
                            record(300);
                        }
                        break;
                    }
                }
            }
            let expected = events.take();
            access.wait(n, output, conflict, || record(300));
            assert_eq!(events.take(), expected);
            let mut first = 0;
            while first < n && pending[first as usize].handle != handle {
                first += 1;
            }
            assert_eq!(Access::idle(handle, n, conflict), first == n);
            let count = if handle != 0 {
                first + u32::from(first < n)
            } else {
                0
            };
            assert!(events.into_inner().into_iter().eq(200..200 + count));
            cases += 1;
        }
    }
    println!("Matched {cases} storage waits and idle queries");
}

pub(crate) fn copies_and_inputs() {
    let mut receipts = [0; 15];
    receipts[..7].copy_from_slice(&[1, 2, 0, 4, 5, 6, 7]);
    let events = RefCell::new(Vec::new());
    let wait = |sequence| {
        events.borrow_mut().push(sequence);
        !matches!(sequence, 2 | 5)
    };
    let invalidate = |handle, sid| {
        assert_eq!((handle, sid), (17, 0));
        events.borrow_mut().push(100);
    };
    assert!(!retirement::copies(&mut receipts, 6, 17, wait, invalidate));
    let expected = [1, 2, 100, 4, 5, 100, 6];
    assert_eq!(*events.borrow(), expected);
    assert_eq!(receipts[..6], [0; 6]);
    assert_eq!(receipts[6], 7);
    assert!(retirement::copies(&mut receipts, 6, 17, wait, invalidate));
    assert_eq!(events.into_inner().len(), expected.len());

    let inputs = core::array::from_fn(|i| Wrapper {
        handle: i as u32 + 1,
        offset: 64,
        shared_read: true,
        surface_id: 12,
        no_sync: i & 1 != 0,
        binning: i & 2 != 0,
        ..Wrapper::default()
    });
    let mut waits = Vec::new();
    let ok = input_waits(&inputs).into_iter().all(|input| {
        let a = input.access;
        assert!(a.offset == 64 && a.shared_read && a.surface_id == 12);
        waits.push(a.handle);
        if input.writer {
            waits.push(a.handle + 100);
            return a.handle != 4;
        }
        true
    });
    assert!(!ok);
    assert_eq!(waits, [1, 3, 103, 4, 104]);
}
