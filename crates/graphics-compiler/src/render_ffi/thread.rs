//! Compiler thread attributes and priority overrides. A renderer can
//! block on a background compile while retaining its pipeline.

use super::pipeline::Runner;
use core::ffi::{c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr;

type Attributes = [u64; 8];
type Thread = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

// SAFETY: pthread.h, pthread/qos.h and sys/sysctl.h on LP64. The native
// compiler checks pthread attribute storage and imports the selected
// SDK's three QoS classes and detached-state constant.
unsafe extern "C" {
    safe static pectin_compile_utility: u32;
    safe static pectin_compile_unspecified: u32;
    safe static pectin_compile_interactive: u32;
    safe static pectin_compile_detached: c_int;

    fn sysctlbyname(
        name: *const c_char,
        output: *mut c_void,
        size: *mut usize,
        input: *mut c_void,
        length: usize,
    ) -> c_int;
    fn qos_class_self() -> u32;
    fn pthread_attr_init(attrs: *mut Attributes) -> c_int;
    fn pthread_attr_setstacksize(attrs: *mut Attributes, size: usize) -> c_int;
    fn pthread_attr_set_qos_class_np(attrs: *mut Attributes, class: u32, priority: c_int) -> c_int;
    fn pthread_attr_setdetachstate(attrs: *mut Attributes, state: c_int) -> c_int;
    fn pthread_attr_destroy(attrs: *mut Attributes) -> c_int;
    fn pthread_create(
        thread: *mut Runner,
        attrs: *const Attributes,
        entry: Thread,
        data: *mut c_void,
    ) -> c_int;
    fn pthread_join(thread: Runner, result: *mut *mut c_void) -> c_int;
    fn pthread_override_qos_class_start_np(
        thread: Runner,
        class: u32,
        priority: c_int,
    ) -> *mut c_void;
    fn pthread_cond_wait(condition: *mut c_void, mutex: *mut c_void) -> c_int;
    fn pthread_override_qos_class_end_np(token: *mut c_void) -> c_int;
}

pub(super) fn active_cpus() -> c_int {
    let mut count: c_int = 0;
    let mut size = size_of::<c_int>();
    // SAFETY: hw.activecpu returns one int. Supply a writable buffer and
    // its exact length, with no new value for this read-only query.
    let result = unsafe {
        sysctlbyname(
            c"hw.activecpu".as_ptr(),
            (&raw mut count).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if result == 0 { count } else { 0 }
}

/// # Safety
/// On success the new thread owns its argument until it returns. Keep
/// the argument and all borrowed state live and stationary through then.
/// Join a non-detached helper exactly once before reusing its storage.
pub(super) unsafe fn spawn(entry: Thread, data: *mut c_void, detached: bool) -> Option<Runner> {
    let mut storage = MaybeUninit::<Attributes>::uninit();
    let attrs = storage.as_mut_ptr();
    let mut thread = MaybeUninit::uninit();
    // SAFETY: Both slots remain stable until creation returns. Destroy
    // every initialized attribute object, even if creation fails.
    unsafe {
        if pthread_attr_init(attrs) != 0 {
            return None;
        }
        // V3D recurses over shader control flow on each compile thread.
        pthread_attr_setstacksize(attrs, 8 << 20);
        // Predicted variants run at utility priority. Helpers inherit the
        // compiling thread's QoS so they cannot outrank WindowServer.
        let class = if detached {
            pectin_compile_utility
        } else {
            qos_class_self()
        };
        pthread_attr_set_qos_class_np(attrs, class, 0);
        if detached {
            pthread_attr_setdetachstate(attrs, pectin_compile_detached);
        }
        let result = pthread_create(thread.as_mut_ptr(), attrs, entry, data);
        pthread_attr_destroy(attrs);
        (result == 0).then(|| thread.assume_init())
    }
}

/// # Safety
/// Lend a valid joinable helper ID. Its argument and output slots must
/// remain exclusively owned by the helper until this join completes.
pub(super) unsafe fn join(thread: Runner) {
    // SAFETY: The compile owner alone consumes this helper's ID.
    unsafe { pthread_join(thread, ptr::null_mut()) };
}

/// # Safety
/// Hold the pipeline mutex with a live runner and no outstanding borrows
/// into the protected fields. Keep both pthread objects alive while waiting.
pub(super) unsafe fn wait(runner: Runner, condition: *mut c_void, mutex: *mut c_void) {
    // SAFETY: The runner is current under the lock. The condition wait
    // releases and reacquires the mutex. End only a successful override.
    unsafe {
        let own = qos_class_self();
        // WindowServer's drawing threads can run at a fixed priority
        // above the named classes. Use the highest class in that case.
        let class = if own == pectin_compile_unspecified {
            pectin_compile_interactive
        } else {
            own
        };
        let token = pthread_override_qos_class_start_np(runner, class, 0);
        pthread_cond_wait(condition, mutex);
        if !token.is_null() {
            pthread_override_qos_class_end_np(token);
        }
    }
}
