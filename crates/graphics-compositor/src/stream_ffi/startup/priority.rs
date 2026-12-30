//! A thread that WindowServer waits on inherits its fixed round-robin
//! priority. Policy updates are best effort, as in compositor/stream.c.

const THREAD_BASIC_INFO: u32 = 3;
const POLICY_RR: i32 = 2;
const THREAD_SCHED_RR_INFO: u32 = 11;
const THREAD_EXTENDED_POLICY: u32 = 1;
const THREAD_PRECEDENCE_POLICY: u32 = 3;

// SAFETY: mach/thread_act.h describes the records as arrays of integer_t.
// stream_abi.c checks each flavor, word count and field offset against the
// SDK. The Linux fixture has no Mach thread and returns failed queries.
unsafe extern "C" {
    #[cfg(target_vendor = "apple")]
    fn pthread_mach_thread_np(thread: super::ThreadId) -> u32;
    #[cfg(not(target_vendor = "apple"))]
    #[link_name = "pectin_stream_thread"]
    safe fn current_thread() -> u32;
    #[cfg_attr(not(target_vendor = "apple"), link_name = "pectin_stream_thread_info")]
    fn thread_info(thread: u32, flavor: u32, info: *mut i32, count: *mut u32) -> i32;
    #[cfg_attr(
        not(target_vendor = "apple"),
        link_name = "pectin_stream_thread_policy_set"
    )]
    fn thread_policy_set(thread: u32, flavor: u32, policy: *mut i32, count: u32) -> i32;
}

#[cfg(target_vendor = "apple")]
fn current_thread() -> u32 {
    // SAFETY: pthread_self returns a live handle for the calling thread.
    unsafe { pthread_mach_thread_np(super::pthread_self()) }
}

pub(super) fn fixed_priority() -> i32 {
    const POLICY: usize = 5;
    const BASE_PRIORITY: usize = 1;
    let thread = current_thread();
    let mut basic = [0; 10];
    let mut count = basic.len() as u32;
    // SAFETY: The live thread's basic record fits in the supplied words.
    let result = unsafe { thread_info(thread, THREAD_BASIC_INFO, basic.as_mut_ptr(), &mut count) };
    if result != 0 || basic[POLICY] != POLICY_RR {
        return 0;
    }
    let mut rr = [0; 5];
    count = rr.len() as u32;
    // SAFETY: This flavor takes a policy_rr_info_data_t in integer words.
    let result = unsafe { thread_info(thread, THREAD_SCHED_RR_INFO, rr.as_mut_ptr(), &mut count) };
    if result != 0 { 0 } else { rr[BASE_PRIORITY] }
}

pub(super) fn inherit(wanted: i32) {
    if wanted == 0 {
        return;
    }
    let thread = current_thread();
    let mut timeshare = 0;
    // SAFETY: This thread's extended policy is one integer word.
    unsafe {
        thread_policy_set(thread, THREAD_EXTENDED_POLICY, &mut timeshare, 1);
    }
    let current = fixed_priority();
    if current != 0 && current != wanted {
        let mut importance = wanted - current;
        // SAFETY: This thread's precedence policy takes one signed delta.
        unsafe {
            thread_policy_set(thread, THREAD_PRECEDENCE_POLICY, &mut importance, 1);
        }
    }
}
