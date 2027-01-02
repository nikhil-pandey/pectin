//! Darwin logging and kernel class registration from kernel/runtime/iokit.cpp
//! at 4fcb5ab2. The C++ wrappers are linked only into the ARM64 driver.
#![allow(
    unsafe_code,
    reason = "Darwin variadic calling convention and borrowed XNU registration lock"
)]

#[cfg(target_os = "none")]
use core::arch::naked_asm;
use core::ffi::CStr;
use core::ffi::{c_char, c_int, c_void};

type Lock = *mut c_void;

// SAFETY: The driver linker binds these exact six kernel symbols from the
// selected release. The signatures match kernel/runtime/darwin_abi.hpp.
// The lock slot belongs to XNU and can be null during early registration.
unsafe extern "C" {
    static kpi_OSKext_sKextLock: Lock;
    fn kpi_IORecursiveLockLock(lock: Lock);
    fn kpi_IORecursiveLockUnlock(lock: Lock);
    fn kpi_OSMetaClass_preModLoad_raw(name: *const c_char) -> *mut c_void;
    fn kpi_OSMetaClass_postModLoad_raw(handle: *mut c_void) -> c_int;
    fn kpi_IOLog(format: *const c_char, ...);
}

/// # Safety
/// Pass a terminated module name and pair each successful call with post
/// on the same thread. The lock slot must be stable over this transaction.
// SAFETY: Native callers register one class group under the load handle.
// XNU loads kexts with sKextLock before sStalledClassesLock. Post can look
// up a kext before releasing the latter, so reversing this order can deadlock.
unsafe fn begin(name: *const c_char) -> *mut c_void {
    // SAFETY: The optional recursive lock is owned by XNU for this whole
    // operation. A failed pre-load has no subsequent post to release it.
    unsafe {
        let lock = kpi_OSKext_sKextLock;
        if !lock.is_null() {
            kpi_IORecursiveLockLock(lock);
        }
        let handle = kpi_OSMetaClass_preModLoad_raw(name);
        if handle.is_null() && !lock.is_null() {
            kpi_IORecursiveLockUnlock(lock);
        }
        handle
    }
}

/// # Safety
/// A non-null handle must come from a successful pre-load on this thread.
// SAFETY: Native registration always forwards the raw post result. As in
// the original wrapper a null handle does not carry a lock acquisition.
unsafe fn end(handle: *mut c_void) -> c_int {
    // SAFETY: The raw post completes before the corresponding release, even
    // when it returns an error. The slot is sampled after the call.
    unsafe {
        let result = kpi_OSMetaClass_postModLoad_raw(handle);
        if !handle.is_null() {
            let lock = kpi_OSKext_sKextLock;
            if !lock.is_null() {
                kpi_IORecursiveLockUnlock(lock);
            }
        }
        result
    }
}

/// Hold XNU's registration locks around class construction. As in the
/// driver entry points, initialization still runs when pre-load fails.
///
/// # Safety
/// Supply a valid module name, register only on the startup thread and
/// return synchronously without unwinding.
pub unsafe fn with_module<T>(name: &CStr, register: impl FnOnce() -> T) -> T {
    // SAFETY: A successful pre-load has exactly one matching post on
    // this thread, including when construction reports failure.
    unsafe {
        let handle = begin(name.as_ptr());
        let result = register();
        if !handle.is_null() {
            end(handle);
        }
        result
    }
}

/// Begin only with a valid load handle. The RP1 serial service ignores
/// the post-load status, while the endpoint requires success.
///
/// # Safety
/// Supply a valid module name, register only on the startup thread and
/// return synchronously without unwinding.
#[cfg(feature = "registration")]
pub unsafe fn with_module_handle<T>(
    name: &CStr,
    register: impl FnOnce() -> T,
) -> Option<(T, c_int)> {
    // SAFETY: Pair each load with post on the same thread, including
    // when class construction fails. Null means begin released its lock.
    unsafe {
        let handle = begin(name.as_ptr());
        if handle.is_null() {
            return None;
        }
        let result = register();
        Some((result, end(handle)))
    }
}

/// # Safety
/// Meet the startup and registration requirements of [`with_module_handle`].
#[cfg(feature = "registration")]
pub unsafe fn with_required_module(name: &CStr, register: impl FnOnce() -> bool) -> bool {
    // SAFETY: Same serialized, non-unwinding transaction as above.
    let result = unsafe { with_module_handle(name, register) };
    matches!(result, Some((true, 0)))
}

#[cfg(all(feature = "native", target_os = "none"))]
// SAFETY: Native callers supply a valid name and pair a successful load
// with post on the same thread.
#[unsafe(export_name = "kpi_OSMetaClass_preModLoad")]
unsafe extern "C" fn pre_mod_load(name: *const c_char) -> *mut c_void {
    // SAFETY: The caller meets the registration contract.
    unsafe { begin(name) }
}

#[cfg(all(feature = "native", target_os = "none"))]
// SAFETY: Native callers supply the matching load handle.
#[unsafe(export_name = "kpi_OSMetaClass_postModLoad")]
unsafe extern "C" fn post_mod_load(handle: *mut c_void) -> c_int {
    // SAFETY: The caller owns the load and registration lock.
    unsafe { end(handle) }
}

/// # Safety
/// Pass a kernel format with one argument matching the supplied word.
/// A string argument must remain valid until the call returns.
pub unsafe fn log_word(format: &CStr, argument: u64) {
    // SAFETY: The freestanding ELF target needs Darwin's stack layout.
    // Hosted builds use the target C variadic convention directly.
    unsafe {
        #[cfg(target_os = "none")]
        log_words(format, &[argument]);
        #[cfg(not(target_os = "none"))]
        kpi_IOLog(format.as_ptr(), argument);
    }
}

/// # Safety
/// Match each format argument with one Darwin variadic stack word.
/// Pointers in the argument list must stay valid throughout the log call.
#[cfg(target_os = "none")]
pub unsafe fn log_words(format: &CStr, arguments: &[u64]) {
    // SAFETY: The assembly copies the initialized words synchronously.
    unsafe { pectin_darwin_iolog_tramp(format.as_ptr(), arguments.as_ptr(), arguments.len()) }
}

/// # Safety
/// The native logger lends a format string and `count` initialized argument
/// words matching that format. The array may be null only for zero arguments.
// SAFETY: The three fixed arguments enter in x0..x2. Darwin expects the
// variadic words at sp, in order. Preserve x0 and restore the aligned stack,
// frame pointer and return address after the call. Use only scratch registers.
#[cfg(target_os = "none")]
#[unsafe(naked)]
#[cfg_attr(feature = "native", unsafe(no_mangle))]
unsafe extern "C" fn pectin_darwin_iolog_tramp(
    format: *const c_char,
    arguments: *const u64,
    count: usize,
) {
    naked_asm!(
        "stp x29, x30, [sp, #-16]!",
        "mov x29, sp",
        "cbz x2, 2f",
        "lsl x3, x2, #3",
        "add x3, x3, #15",
        "and x3, x3, #~15",
        "sub sp, sp, x3",
        "mov x4, #0",
        "1:",
        "ldr x5, [x1, x4, lsl #3]",
        "str x5, [sp, x4, lsl #3]",
        "add x4, x4, #1",
        "cmp x4, x2",
        "b.lo 1b",
        "2:",
        "bl {log}",
        "mov sp, x29",
        "ldp x29, x30, [sp], #16",
        "ret",
        log = sym kpi_IOLog,
    );
}
