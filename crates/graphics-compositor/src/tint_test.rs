//! The two-connection workload in tests/graphics/test_tint_wait.c at d1d7cff2.
//! A scalar call takes shared access. Mapping a new buffer needs exclusive
//! access and would block indefinitely on the sleeping connection.
#![forbid(unsafe_code)]

mod tint;

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tint::{Connection, DONE, FAILED, LATER};

// IOReturn.h values also used by kernel/runtime/darwin_abi.hpp.
const ABORTED: i32 = 0xe000_02eb_u32 as i32;
const UNSUPPORTED: i32 = 0xe000_02c7_u32 as i32;
const NOT_OPEN: i32 = 0xe000_02cd_u32 as i32;
const DRAWS: usize = 1;
const WAITS: usize = 2;

#[derive(Default)]
struct State {
    wanted: u64,
    shown: u64,
    changes: u64,
    closed: bool,
    refuses: bool,
    asleep: bool,
    interrupts: u32,
    answer: u32,
    handed: u32,
    failures: u32,
    taken: bool,
}

#[derive(Default)]
struct Kernel {
    connection: [RwLock<()>; 3],
    state: Mutex<State>,
    event: Condvar,
    drawn: AtomicU32,
}

struct Port<'a> {
    kernel: &'a Kernel,
    number: usize,
}

impl Connection for Port<'_> {
    fn scalar(&self, selector: u32, input: &[u64], output: &mut [u64]) -> i32 {
        assert_eq!(selector, 21);
        let kernel = self.kernel;
        if matches!(input[0], 1 | 2) {
            assert_eq!(self.number, DRAWS);
            assert_eq!(input.len(), 5);
            assert_eq!((input[1], input[2], input[4]), (7, 1, 0));
            let mut state = kernel.state.lock().unwrap();
            state.handed += 1;
            let failed = if input[0] == 2 {
                input[3] != 1
            } else {
                state.taken
            };
            state.failures += u32::from(failed);
            return if input[0] == 1 && state.taken {
                UNSUPPORTED
            } else {
                0
            };
        }

        assert_eq!((input.len(), input[0], output.len()), (4, 8, 3));
        let _shared = kernel.connection[self.number].read().unwrap();
        let mut state = kernel.state.lock().unwrap();
        let mut status = if state.refuses && self.number == DRAWS {
            UNSUPPORTED
        } else {
            0
        };
        while status == 0
            && !state.closed
            && (state.wanted == state.shown || state.changes == input[2])
        {
            if state.interrupts != 0 {
                state.interrupts -= 1;
                status = ABORTED;
                break;
            }
            state.asleep = true;
            kernel.event.notify_all();
            state = kernel.event.wait(state).unwrap();
        }
        state.asleep = false;
        if status == 0 && state.closed {
            status = NOT_OPEN;
        }
        output.copy_from_slice(&[0, 7, state.changes]);
        status
    }

    fn pause(&self, microseconds: u32) {
        thread::sleep(Duration::from_micros(microseconds.into()));
    }
}

impl Kernel {
    fn maps(&self) -> bool {
        for _ in 0..100 {
            if self.connection[DRAWS].try_write().is_ok() {
                return true;
            }
            thread::sleep(Duration::from_micros(2_000));
        }
        false
    }

    fn draw(&self, context: &AtomicU32, display: u32, surface: u32) -> u32 {
        assert!(std::ptr::eq(context, &self.drawn));
        assert_eq!((display, surface), (0, 7));
        assert!(self.maps());
        let mut state = self.state.lock().unwrap();
        let result = std::mem::replace(&mut state.answer, DONE);
        if result == DONE {
            state.shown = state.wanted;
        }
        self.event.notify_all();
        drop(state);
        context.fetch_add(1, SeqCst);
        result
    }

    fn until_asleep(&self) -> u64 {
        let state = self.state.lock().unwrap();
        self.event
            .wait_while(state, |state| !state.asleep)
            .unwrap()
            .shown
    }

    fn set(&self, matrix: u64, first: u32) {
        let mut state = self.state.lock().unwrap();
        state.wanted = matrix;
        state.changes += 1;
        state.answer = first;
        state.asleep = false;
        self.event.notify_all();
    }

    fn start(self: &Arc<Self>, number: usize, version: Version) -> JoinHandle<i32> {
        let kernel = Arc::clone(self);
        thread::spawn(move || {
            let port = Port {
                kernel: &kernel,
                number,
            };
            let draw = |display, surface| kernel.draw(&kernel.drawn, display, surface);
            match version {
                Version::Original => reference_wait(&port, draw),
                Version::Current => port.follow(draw),
            }
        })
    }

    fn end(&self, worker: JoinHandle<i32>) -> i32 {
        self.state.lock().unwrap().closed = true;
        self.event.notify_all();
        let result = worker.join().unwrap();
        self.state.lock().unwrap().closed = false;
        result
    }
}

// Independent packet construction and control flow from the comparison
// branch of graphics/metal/renderer/tint.h at d1d7cff2.
fn reference_wait(port: &Port<'_>, draw: impl Fn(u32, u32) -> u32) -> i32 {
    let mut input = [8, 0, 0xffff_ffff, 0xffff_ffff];
    loop {
        let mut out = [0; 3];
        let status = port.scalar(21, &input, &mut out);
        if status == ABORTED {
            continue;
        }
        if status != 0 || out[0] > 1 {
            return status;
        }
        let answer = draw(out[0] as u32, out[1] as u32);
        if answer == LATER {
            port.pause(2_000);
        }
        if answer == FAILED {
            input[2 + out[0] as usize] = out[2];
        }
    }
}

fn reference_handoff(port: &Port<'_>, drawn: i32, job: u64, holds: &mut u32) -> u32 {
    let untouched = drawn == -1;
    if !untouched {
        *holds = 0;
    }
    let action = if drawn == 1 { 1 } else { 2 };
    let value = if drawn == 1 {
        job
    } else {
        u64::from(untouched)
    };
    let status = port.scalar(21, &[action, 7, 1, value, 0], &mut []);
    if untouched {
        return LATER;
    }
    if drawn != 1 {
        return FAILED;
    }
    if status == 0 { DONE } else { LATER }
}

#[derive(Clone, Copy)]
enum Version {
    Original,
    Current,
}

fn gives_way(kernel: &Kernel, version: Version) {
    let port = Port {
        kernel,
        number: DRAWS,
    };
    let finish = |drawn, job, holds: &mut u32| match version {
        Version::Original => reference_handoff(&port, drawn, job, holds),
        Version::Current => port.handoff(drawn, 7, 1, job, 0, holds),
    };
    let mut holds = 7;
    for _ in 0..200 {
        assert_eq!(finish(-1, 0, &mut holds), LATER);
    }
    let state = kernel.state.lock().unwrap();
    assert_eq!((state.handed, state.failures, holds), (200, 0, 7));
    drop(state);
    assert_eq!(finish(1, 1, &mut holds), DONE);
    assert_eq!((kernel.state.lock().unwrap().failures, holds), (0, 0));
    holds = 7;
    assert_eq!(finish(0, 0, &mut holds), FAILED);
    assert_eq!((kernel.state.lock().unwrap().failures, holds), (1, 0));
    holds = 7;
    kernel.state.lock().unwrap().taken = true;
    assert_eq!(finish(1, 9, &mut holds), LATER);
    assert_eq!((kernel.state.lock().unwrap().failures, holds), (2, 0));
    println!("PASS a redraw that gives way costs macOS nothing");
}

fn workload(version: Version) {
    let kernel = Arc::new(Kernel::default());
    gives_way(&kernel, version);

    let worker = kernel.start(DRAWS, version);
    kernel.until_asleep();
    assert!(!kernel.maps());
    assert_eq!(kernel.end(worker), NOT_OPEN);
    assert!(kernel.maps());

    kernel.state.lock().unwrap().refuses = true;
    let worker = kernel.start(DRAWS, version);
    assert_eq!(worker.join().unwrap(), UNSUPPORTED);
    assert!(kernel.maps());

    kernel.state.lock().unwrap().interrupts = 3;
    let worker = kernel.start(WAITS, version);
    kernel.until_asleep();
    assert!(kernel.maps());
    assert_eq!(kernel.drawn.load(SeqCst), 0);
    for step in 1..=50 {
        kernel.set(step, if step % 5 == 0 { LATER } else { DONE });
        assert!(kernel.maps());
    }
    assert_eq!(kernel.until_asleep(), 50);
    assert!(kernel.maps());

    let before = kernel.drawn.load(SeqCst);
    kernel.set(51, FAILED);
    assert_eq!(kernel.until_asleep(), 50);
    assert_eq!(kernel.drawn.load(SeqCst), before + 1);
    kernel.set(0, DONE);
    assert_eq!(kernel.until_asleep(), 0);
    assert_eq!(kernel.drawn.load(SeqCst), before + 2);

    kernel.set(52, DONE);
    kernel.until_asleep();
    kernel.set(0, FAILED);
    assert_eq!(kernel.until_asleep(), 52);
    {
        // macOS draws this picture itself, allowing a later return to normal.
        let mut state = kernel.state.lock().unwrap();
        state.wanted = 53;
        state.shown = 53;
        state.changes += 1;
    }
    kernel.set(0, DONE);
    assert_eq!(kernel.until_asleep(), 0);
    assert_eq!(kernel.end(worker), NOT_OPEN);
    println!("PASS waiting for display colors never holds up the connection that draws");
}

#[test]
fn tint_wait() {
    workload(Version::Original);
    workload(Version::Current);
}
