//! Command stream workload from tests/graphics/test_stream.c at dafd44e7.
//! The worker and the ring live for the test process, as in WindowServer.

#[cfg(target_vendor = "apple")]
mod darwin;

use super::{
    Consumer, Op, begin, drain, end, lock, next, on_worker, position, startup, unlock, wait_until,
};
use crate::stream::awaited;
use core::ffi::c_void;
use core::ptr::{null_mut, without_provenance_mut};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::thread;
use std::time::Duration;

const NUMBER: u32 = 1;
const BLOB: u32 = 2;
const SLOW: u32 = 3;
const NESTED: u32 = 4;
const ASK: u32 = 5;
const THREADS: usize = 4;
const EACH: u32 = 40_000;

static RAN: AtomicU64 = AtomicU64::new(0);
static SUM: AtomicU64 = AtomicU64::new(0);
static LAST: [AtomicU32; THREADS + 1] = [const { AtomicU32::new(0) }; THREADS + 1];
static STATE: AtomicU32 = AtomicU32::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);
static NEXT_KIND: AtomicU32 = AtomicU32::new(0);
static ANSWER: AtomicBool = AtomicBool::new(false);

fn sleep(microseconds: u64) {
    thread::sleep(Duration::from_micros(microseconds));
}

fn with_state<T>(f: impl FnOnce() -> T) -> T {
    lock();
    let result = f();
    // SAFETY: This thread just took the lock, or already owns it on the worker.
    unsafe { unlock() };
    result
}

/// # Safety
/// The unique consumer must hold this published record and the state lock
/// until the check completes, including when it asks for a retry.
unsafe fn run(op: *const Op) -> bool {
    assert!(on_worker());
    // SAFETY: The consumer acquired this initialized header from the ring.
    let header = unsafe { &*op };
    if header.kind == ASK {
        // SAFETY: The held record pins all following published headers.
        let following = unsafe { next(op).as_ref() };
        ASKED.fetch_add(1, Relaxed);
        if following.is_none() && !awaited() && !ANSWER.load(Acquire) {
            return false;
        }
        NEXT_KIND.store(following.map_or(0, |record| record.kind), Relaxed);
    }

    // Lock and unlock must have no effect on the worker.
    with_state(|| {
        STATE.fetch_add(1, Relaxed);
        let data = op.wrapping_add(1).cast::<u8>();
        match header.kind {
            NUMBER => {
                // SAFETY: Number records publish two initialized words after the header.
                let [who, value] = unsafe { data.cast::<[u32; 2]>().read() };
                let last = &LAST[who as usize];
                assert_eq!(value, last.load(Relaxed) + 1);
                last.store(value, Relaxed);
            }
            BLOB => {
                let n = header.object.addr();
                assert!(header.bytes as usize >= size_of::<Op>() + n);
                assert_eq!(data.addr() & 15, 0);
                // SAFETY: This record contains n initialized bytes before any padding.
                let payload = unsafe { core::slice::from_raw_parts(data, n) };
                for (i, &byte) in payload.iter().enumerate() {
                    assert_eq!(byte, (n * 7 + i) as u8);
                }
                SUM.fetch_add(n as u64, Relaxed);
            }
            SLOW => sleep(20_000),
            NESTED => drain(), // The worker must never wait for itself.
            ASK => {}
            _ => panic!("unexpected operation {}", header.kind),
        }
        RAN.fetch_add(1, Relaxed);
        STATE.fetch_sub(1, Relaxed);
    });
    true
}

/// # Safety
/// Only the successful pthread launch in start may call this entry, once.
unsafe extern "C" fn worker(arg: *mut c_void) -> *mut c_void {
    // SAFETY: The launch transfers one initialized Start<()> to this worker.
    unsafe { startup::take::<()>(arg) };
    #[cfg(target_vendor = "apple")]
    darwin::identify_worker();
    let mut consumer = Consumer::default();
    loop {
        // SAFETY: This is the sole consumer. Stop borrowing all payloads
        // before releasing the state lock and advancing or retrying.
        unsafe {
            let record = consumer.acquire();
            let done = run(record.op);
            consumer.finish(record.size, done);
        }
    }
}

#[derive(Clone, Copy)]
struct Stream;

enum Command {
    Number(u32, u32),
    Blob(usize),
    Slow,
    Nested,
    Ask,
}

impl Stream {
    fn start() -> Self {
        // SAFETY: The worker takes exactly one unit job and accesses only
        // process-lifetime storage. Repeated startup shares the once predicate.
        assert!(unsafe { startup::start(worker, ()) });
        Self
    }

    fn submit(self, command: Command, signal: bool) {
        let (kind, bytes) = match command {
            Command::Number(..) => (NUMBER, size_of::<[u32; 2]>()),
            Command::Blob(n) => (BLOB, n),
            Command::Slow => (SLOW, 0),
            Command::Nested => (NESTED, 0),
            Command::Ask => (ASK, 0),
        };
        let object = if kind == BLOB {
            without_provenance_mut(bytes)
        } else {
            null_mut()
        };
        // SAFETY: Only producers submit after startup. The blob length is
        // carried as an opaque integer. No record holds borrowed objects.
        let payload = unsafe { begin(kind, object, bytes) };
        assert!(!payload.is_null());
        match command {
            Command::Number(who, value) => {
                // SAFETY: This producer exclusively owns two aligned words.
                unsafe { payload.cast::<[u32; 2]>().write([who, value]) };
            }
            Command::Blob(n) => {
                for i in 0..n {
                    // SAFETY: The unpublished payload is contiguous for n bytes.
                    unsafe { payload.cast::<u8>().add(i).write((n * 7 + i) as u8) };
                }
            }
            _ => {}
        }
        // SAFETY: This thread finished writing its entire reservation.
        unsafe { end(signal) };
    }

    fn number(self, who: u32, value: u32) {
        self.submit(Command::Number(who, value), value.is_multiple_of(3));
    }

    fn record(self, who: u32) {
        for value in 1..=EACH {
            self.number(who, value);
            if value % 5000 == 0 {
                assert_eq!(with_state(|| STATE.load(Relaxed)), 0);
            }
            if value % 9000 == 0 {
                sleep(2000);
            }
        }
    }
}

fn reset_counts() {
    drain();
    LAST[0].store(0, Relaxed);
    RAN.store(0, Relaxed);
}

#[test]
fn command_stream() {
    #[cfg(target_vendor = "apple")]
    darwin::set_priority();
    Stream::start();
    let stream = Stream::start();
    assert!(!on_worker());
    drain();
    stream.number(0, 1);
    reset_counts();

    #[cfg(target_vendor = "apple")]
    darwin::check_scheduling(stream);

    // A waiter wakes the sleeping worker for an unsignalled operation.
    sleep(5000);
    stream.number(0, 1);
    drain();
    assert_eq!(RAN.load(Relaxed), 1);
    assert_eq!(LAST[0].load(Relaxed), 1);

    stream.submit(Command::Slow, true);
    let slow = position();
    stream.number(0, 2);
    assert!(RAN.load(Relaxed) < 3);
    wait_until(slow);
    assert!(RAN.load(Relaxed) >= 2);
    stream.submit(Command::Nested, true);
    drain();
    assert_eq!(RAN.load(Relaxed), 4);

    // A deferred operation can finish on an answer, a following record or a waiter.
    stream.submit(Command::Ask, true);
    sleep(20_000);
    assert_eq!(RAN.load(Relaxed), 4);
    with_state(|| {});
    ANSWER.store(true, Release);
    while RAN.load(Relaxed) == 4 {
        sleep(100);
    }
    drain();
    assert_eq!(RAN.load(Relaxed), 5);
    assert!(ASKED.load(Relaxed) > 1);
    ANSWER.store(false, Relaxed);
    stream.submit(Command::Ask, true);
    sleep(2000);
    stream.number(0, 3);
    while RAN.load(Relaxed) < 7 {
        sleep(100);
    }
    drain();
    assert_eq!(RAN.load(Relaxed), 7);
    assert_eq!(NEXT_KIND.load(Relaxed), NUMBER);
    stream.submit(Command::Ask, true);
    drain();
    assert_eq!(RAN.load(Relaxed), 8);
    assert_eq!(NEXT_KIND.load(Relaxed), 0);

    // Sizes that fill the ring and wrap around its end.
    // SAFETY: This producer has no reservation. An oversized blob must fail.
    assert!(unsafe { begin(BLOB, null_mut(), 64 << 20) }.is_null());
    let mut expected = 0;
    for i in 0..3000 {
        let n = if i % 11 == 0 {
            200_000 + i
        } else {
            (i * 37) % 3000
        };
        stream.submit(Command::Blob(n), i % 2 != 0);
        expected += n as u64;
    }
    drain();
    assert_eq!(SUM.load(Relaxed), expected);

    let producers: [_; THREADS] =
        core::array::from_fn(|i| thread::spawn(move || stream.record((i + 1) as u32)));
    for producer in producers {
        producer.join().unwrap();
    }
    drain();
    for last in &LAST[1..] {
        assert_eq!(last.load(Relaxed), EACH);
    }
    assert_eq!(
        RAN.load(Relaxed),
        8 + 3000 + THREADS as u64 * u64::from(EACH)
    );
}
