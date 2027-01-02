//! Exercise all prefixes of each native queue, including detaching and reusing it.
use super::*;

pub(crate) fn drains() {
    let mut queue = Queue::default();
    for n in 0..=32 {
        for popped in 0..=n {
            let mut jobs: [Job; 33] = core::array::from_fn(|_| Job {
                next: null_mut(),
                pipeline: null_mut(),
                variant: null_mut(),
            });
            let base = jobs.as_mut_ptr();
            // SAFETY: This thread owns the queue and the full array of disjoint
            // nodes. All indices are within the array. Each node is pushed
            // exactly once and remains live until both lists are empty.
            unsafe {
                for i in 0..n {
                    queue.push(base.add(i));
                }
                for i in 0..popped {
                    assert_eq!(queue.pop(), base.add(i));
                }
                assert_eq!(
                    queue.tail,
                    if popped < n {
                        base.add(n - 1)
                    } else {
                        null_mut()
                    }
                );
                let mut detached = queue.drain();
                assert!(queue.head.is_null() && queue.tail.is_null());
                queue.push(base.add(n));
                for i in popped..n {
                    assert_eq!(detached, base.add(i));
                    detached = (*detached).next;
                }
                assert!(detached.is_null());
                assert_eq!(queue.pop(), base.add(n));
                assert!(queue.pop().is_null());
            }
        }
    }
}
