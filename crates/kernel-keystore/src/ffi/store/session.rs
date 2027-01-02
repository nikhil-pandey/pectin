//! Store publication, bounded startup wait and lock ownership from
//! kernel/runtime/nvstore_ean.cpp at ad6c7624.
use super::{Object, STORE, Store, io::Io, log, publication, registry, sys};
use crate::identity::{BOARD_OTP, BoardKeys};
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

static LOCK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static MODE: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
static DEADLINE: AtomicU64 = AtomicU64::new(0);
static mut IO: Io = Io::EMPTY;
// Written under the store lock and immutable after the persistent mode release.
static mut ROOT_ID: u64 = 0;
static mut ROOT_LABEL: [u8; 64] = [0; 64];
static mut IDENTITY: Option<&'static BoardKeys> = None;
static mut REBIND: bool = false;

pub(super) fn mode() -> u32 {
    MODE.load(Ordering::Acquire)
}

pub fn persistent() -> bool {
    mode() == 1
}

fn event() -> Object {
    MODE.as_ptr().cast()
}

fn store_lock() -> Object {
    let lock = LOCK.load(Ordering::Acquire);
    if !lock.is_null() {
        return lock;
    }
    // SAFETY: The winning handle stays live for the boot. Only the thread
    // losing the publication race discards its own unshared allocation.
    unsafe {
        let fresh = sys::create();
        if fresh.is_null() {
            return fresh;
        }
        match LOCK.compare_exchange(ptr::null_mut(), fresh, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => fresh,
            Err(winner) => {
                sys::free(fresh);
                winner
            }
        }
    }
}

pub(crate) struct Guard(Object);

impl Guard {
    /// # Safety
    /// Supply a live IO lock for the entire guard lifetime or a null handle.
    pub(crate) unsafe fn enter(lock: Object) -> Self {
        if !lock.is_null() {
            // SAFETY: This thread owns the guard until synchronous drop.
            unsafe {
                sys::acquire(lock);
            }
        }
        Self(lock)
    }

    fn wake(&self) {
        // SAFETY: Each caller holds a real guard. The event lives for the boot.
        unsafe {
            sys::wake(self.0, event(), false);
        }
    }

    fn decide(&self, persistent: bool, reason: &CStr) {
        if mode() != 0 {
            return;
        }
        MODE.store(if persistent { 1 } else { 2 }, Ordering::Release);
        publication::publish();
        self.wake();
        let label = if persistent {
            c"PERSISTENT"
        } else {
            c"VOLATILE (RAM only)"
        };
        // SAFETY: Both strings are NUL-terminated for the synchronous log.
        unsafe {
            log(
                c"[pectin:nv] store mode: %s (%s)\n",
                &[label.as_ptr() as u64, reason.as_ptr() as u64],
            );
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: The constructor acquired this handle on the same thread.
            unsafe {
                sys::unlock(self.0);
            }
        }
    }
}

fn acquire() -> Option<Guard> {
    let lock = store_lock();
    if lock.is_null() {
        return None;
    }
    // SAFETY: store_lock publishes a permanent handle.
    Some(unsafe { Guard::enter(lock) })
}

fn wait() {
    if mode() != 0 {
        return;
    }
    let Some(guard) = acquire() else { return };
    let initial = registry::now_us().wrapping_add(30_000_000);
    let mut logged = false;
    while mode() == 0 {
        let now = registry::now_us();
        let deadline = DEADLINE.load(Ordering::Acquire);
        let limit = if deadline == 0 { initial } else { deadline };
        if now >= limit {
            guard.decide(
                false,
                if deadline == 0 {
                    c"kext entry not reached in 30 s (keystore blocks bsd_init?)"
                } else {
                    c"no verified startup keystore appeared in time"
                },
            );
            return;
        }
        // SAFETY: SleepDeadline atomically drops the held lock and returns
        // with it reacquired. No borrow of the journal spans that interval.
        unsafe {
            if !logged {
                logged = true;
                log(c"[pectin:nv] keystore waiting for the keystore...\n", &[]);
            }
            let mut ticks = 0;
            sys::to_absolute((limit - now).wrapping_mul(1000), &mut ticks);
            sys::sleep(guard.0, event(), sys::now().wrapping_add(ticks), 0);
        }
    }
}

pub(super) fn locked(unavailable: u32, action: impl FnOnce(&Io, &mut Store) -> u32) -> u32 {
    wait();
    let Some(_guard) = acquire() else {
        return unavailable;
    };
    let io = &raw const IO;
    let store = &raw mut STORE;
    // SAFETY: The guard serializes recovery and all image operations. No
    // operation can lend the store to a nested caller or return a borrow.
    unsafe { action(&*io, &mut *store) }
}

fn probe() {
    let mut record = registry::Probe::EMPTY;
    let mut media_id = 0;
    let mut label = [0; 64];
    // The probe only uses the allocator before taking the lock.
    let result = record.discover(
        &Io::EMPTY,
        &MODE,
        DEADLINE.load(Ordering::Acquire),
        &mut media_id,
        &mut label,
    );
    let Some(guard) = acquire() else { return };
    if mode() != 0 {
        return;
    }
    if let Err(reason) = result {
        guard.decide(false, reason);
        return;
    }
    // SAFETY: Initialization and recovery share this guard. A successful
    // resolution supplies validated disk geometry, a static bus label and a
    // permanent root identity. No reader observes them before the release.
    unsafe {
        let Some(keys) = IDENTITY else {
            guard.decide(
                false,
                c"board identity unavailable (mailbox); not binding the store",
            );
            return;
        };
        ROOT_ID = media_id;
        let destination = &raw mut ROOT_LABEL;
        crate::identity::copy_field(&mut *destination, &label);
        let info = &record.disk.reference;
        let (vendor, product) = (info.vendor, info.product);
        let io = &raw mut IO;
        let io = &mut *io;
        io.bind(&record.disk, record.first);
        let store = &raw mut STORE;
        let store = &mut *store;
        crate::identity::copy_field(&mut store.marker, &keys.key_check);
        let result = store.open(io, REBIND);
        log(
            c"[pectin:nv] startup keystore @ LBA %llu..%llu on %s %04x:%04x\n",
            &[
                record.first,
                record.last,
                record.name as u64,
                vendor.into(),
                product.into(),
            ],
        );
        guard.decide(
            result.is_ok(),
            result.err().unwrap_or(c"keystore partition opened"),
        );
    }
}

#[cfg(not(native_nvstore_host))]
unsafe extern "C" fn thread(_: Object) {
    probe();
}

pub(crate) fn attached() {
    if mode() != 0 || STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    #[cfg(native_nvstore_host)]
    probe();
    #[cfg(not(native_nvstore_host))]
    // SAFETY: No borrowed arguments cross thread creation. A failed launch
    // permits the next attachment notification to try again.
    unsafe {
        if sys::create_thread(thread, ptr::null_mut()).is_null() {
            STARTED.store(false, Ordering::Release);
            log(
                c"[pectin:nv] could not start the startup media probe thread\n",
                &[],
            );
        }
    }
}

fn option(name: &CStr, default: i32) -> (bool, i32) {
    let mut value = default;
    // SAFETY: All store options are four-byte boot arguments.
    let found = unsafe { registry::read_arg(name.as_ptr(), (&raw mut value).cast(), 4) };
    (found != 0, value)
}

/// # Safety
/// Run once during serialized startup before disk attachments. Supply the
/// validated IOService slots after publishing the permanent board keys.
pub unsafe fn initialize_store(slots: &[u32; 5]) {
    let lock = store_lock();
    if lock.is_null() {
        // SAFETY: Static message with no arguments.
        unsafe {
            log(c"[pectin:nv] no lock; store disabled\n", &[]);
        }
        return;
    }
    // SAFETY: Class creation must precede service registration in the
    // early module window, including when persistent storage is disabled.
    unsafe {
        if !publication::prepare() {
            log(
                c"[pectin:nv] ERROR: could not register the PectinNVStoreEAN metaclass\n",
                &[],
            );
        }
    }
    let disabled = option(c"pectin_nv", 1) == (true, 0);
    let rebind = option(c"pectin_nv_rebind", 0).1 == 1;
    let wait = option(c"pectin_nv_wait", 45).1.clamp(5, 600) as u32;
    #[cfg(native_nvstore_host)]
    let keys = crate::nvstore_host::firmware::identity();
    #[cfg(not(native_nvstore_host))]
    // SAFETY: Serialized board discovery completed before store startup.
    let keys = unsafe { crate::ffi::identity::published() };
    let valid = keys.source != 0;
    let source = match keys.source {
        BOARD_OTP => c"board-otp",
        1 => c"board-identity",
        _ => c"unavailable",
    };
    // SAFETY: Initialization publishes keys and the deadline under the lock.
    // The format uses four C strings and two unsigned words.
    unsafe {
        let guard = Guard::enter(lock);
        REBIND = rebind;
        IDENTITY = valid.then_some(keys);
        let deadline = registry::now_us().wrapping_add(u64::from(wait) * 1_000_000);
        DEADLINE.store(deadline, Ordering::Release);
        guard.wake();
        log(
            c"[pectin:nv] init: identity %s (uid=%s rev=%08x), wait %us%s%s\n",
            &[
                (if valid { c"ok" } else { c"UNAVAILABLE" }).as_ptr() as u64,
                source.as_ptr() as u64,
                keys.board_rev.into(),
                wait.into(),
                (if rebind { c", rebind" } else { c"" }).as_ptr() as u64,
                (if disabled { c", disabled" } else { c"" }).as_ptr() as u64,
            ],
        );
        if disabled {
            guard.decide(false, c"pectin_nv=0");
        }
    }
    // SAFETY: Still in early startup, outside the lock. USB has no native
    // attachment callback and therefore starts the probe here.
    unsafe {
        if !publication::register(slots) {
            log(
                c"[pectin:nv] ERROR: could not register the AppleNVMeEAN service\n",
                &[],
            );
        }
        if !disabled && sys::usb() {
            attached();
        }
    }
}

/// # Safety
/// Lend the terminated BSD root name through this synchronous report.
pub unsafe fn verify_root(id: u64, name: *const c_char) {
    if !persistent() {
        return;
    }
    // SAFETY: The acquire above observes the immutable identity and root
    // label. Both log arguments remain terminated until the call returns.
    unsafe {
        let label = (&raw const ROOT_LABEL) as u64;
        if id != 0 && id == ROOT_ID {
            log(
                c"[pectin:nv] keystore is on the startup disk of BSD root %s (%s)\n",
                &[name as u64, label],
            );
        } else {
            log(c"[pectin:nv] ERROR: keystore was bound to the IOMedia selected by %s, but BSD root %s is a different IOMedia\n",&[label,name as u64]);
        }
    }
}
