//! Deterministic IOKit operations from tests/graphics/test_mip_cache.c
//! at c908691f. The compiler fixture runs all of its waits on one thread.
//! Unscripted clients still go through the ordinary IOKit implementation.

use super::Client;
use crate::abi::SubmitTfu;
use core::cell::RefCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Default)]
pub struct State {
    pub completed: u64,
    pub failed_receipt: u64,
    pub reject_submit: bool,
    pub queued_copies: u32,
    pub checked_copies: u32,
    pub waited_writers: u32,
    pub last_write: u32,
    pub waited_handle: u32,
    pub copy_fails: bool,
}

struct Script {
    client: *mut c_void,
    count: &'static AtomicU32,
    state: State,
}

std::thread_local! {
    static QUEUE: RefCell<Option<Script>> = const { RefCell::new(None) };
}

/// # Safety
/// Supply the compiler's stationary IOKit client. The fixture owns the
/// compute flag exclusively and accesses the render count atomically.
pub unsafe fn client_slots(client: *mut c_void) -> (*mut bool, *mut AtomicU32) {
    let client = client.cast::<Client>();
    // SAFETY: These disjoint fields live through the last scripted wait.
    unsafe {
        (
            &raw mut (*client).queued_compute,
            &raw mut (*client).render_pending,
        )
    }
}

/// Supply the address of the compiler's own connection for identity checks
/// and its process-lifetime in-flight counter for receipt assignment.
pub fn install(client: *mut c_void, count: &'static AtomicU32) {
    QUEUE.set(Some(Script {
        client,
        count,
        state: State::default(),
    }));
}

pub fn update<T>(change: impl FnOnce(&mut State) -> T) -> T {
    QUEUE.with_borrow_mut(|slot| change(&mut slot.as_mut().unwrap().state))
}

pub fn state() -> State {
    update(|state| *state)
}

fn request<T>(client: *mut Client, perform: impl FnOnce(&mut Script) -> T) -> Option<T> {
    QUEUE.with_borrow_mut(|slot| {
        let script = slot.as_mut()?;
        assert_eq!(script.client, client.cast());
        Some(perform(script))
    })
}

pub(super) fn enqueue(client: *mut Client) -> Option<u64> {
    request(client, |s| {
        if s.state.reject_submit {
            0
        } else {
            s.state.completed + u64::from(s.count.load(Ordering::SeqCst)) + 1
        }
    })
}

pub(super) fn finish(client: *mut Client, sequence: u64) -> Option<bool> {
    request(client, |s| {
        s.state.completed += 1;
        assert_eq!(sequence, s.state.completed);
        sequence != 3 && sequence != s.state.failed_receipt
    })
}

pub(super) fn copy(client: *mut Client, job: &SubmitTfu) -> Option<u64> {
    request(client, |s| {
        assert_ne!(job.bo_handles[0], 0);
        s.state.queued_copies += 1;
        1000 + u64::from(s.state.queued_copies)
    })
}

pub(super) fn wait(client: *mut Client, sequence: u64) -> Option<bool> {
    request(client, |s| {
        assert!(sequence > 1000);
        s.state.checked_copies += 1;
        !s.state.copy_fails
    })
}

pub(super) fn note(handle: u32, sequence: u64) -> bool {
    QUEUE.with_borrow_mut(|slot| {
        let Some(s) = slot else { return false };
        assert_ne!(handle, 0);
        assert_ne!(sequence, 0);
        s.state.last_write = handle;
        true
    })
}

pub(super) fn writer(client: *mut Client, handle: u32) -> Option<bool> {
    request(client, |s| {
        s.state.waited_writers += 1;
        s.state.waited_handle = handle;
        true
    })
}
