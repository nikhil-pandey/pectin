//! Board acquisition and cache publication from keystore_identity.cpp at 33de758c.

use core::ffi::CStr;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::sync::atomic::{AtomicBool, Ordering};
use pectin_platform_mailbox_channel::Channel;

use crate::identity::{self, BoardKeys, HardwareInputs};
use crate::{board, erase};

const _: () = {
    assert!(size_of::<BoardKeys>() == 92 && align_of::<BoardKeys>() == 4);
    assert!(offset_of!(BoardKeys, source) == 0 && offset_of!(BoardKeys, board_rev) == 4);
    assert!(offset_of!(BoardKeys, has_serial) == 8 && offset_of!(BoardKeys, identity) == 9);
    assert!(offset_of!(BoardKeys, key_check) == 41 && offset_of!(BoardKeys, uid_key) == 57);
};

static READY: AtomicBool = AtomicBool::new(false);
static mut KEYS: MaybeUninit<BoardKeys> = MaybeUninit::uninit();

/// # Safety
/// The serialized startup caller must finish init before entering EAN.
#[cfg(not(native_nvstore_host))]
pub(super) unsafe fn published() -> &'static BoardKeys {
    let cache = &raw const KEYS;
    // SAFETY: Board startup initialized every field and never replaces it.
    unsafe { (*cache).assume_init_ref() }
}

/// # Safety
/// The serial board startup path must complete the first call before AES
/// registration permits concurrent readers. No provider may reenter during
/// acquisition. Lend the revision cache exclusively on that first call and
/// retain the initialized channel and synchronous callbacks for the call.
pub unsafe fn init(
    channel: &Channel,
    revision: *mut u32,
    prepare: extern "C" fn() -> bool,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
    report: unsafe fn(&CStr, &[u64]),
) -> *const BoardKeys {
    let collect = |input: &mut HardwareInputs| {
        // SAFETY: Only the first call reaches the boot-owned revision.
        let revision = unsafe { &mut *revision };
        board::collect(
            input,
            channel,
            revision,
            || prepare(),
            |address| {
                // SAFETY: The native getter writes at most six bytes synchronously.
                unsafe { ethernet(address.as_mut_ptr()) }
            },
        );
    };
    // SAFETY: Startup is serialized before any readers. The logger receives
    // each static format and its matching stack words for one synchronous call.
    unsafe { initialize(collect, |format, words| report(format, words)) }
}

#[cfg(target_os = "none")]
// SAFETY: Native AES and Rust EAN callers share the same permanent board cache.
// The mailbox supplies its boot-owned revision location and both providers.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_init(
    channel: &Channel,
    revision: *mut u32,
    prepare: extern "C" fn() -> bool,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
) -> *const BoardKeys {
    // SAFETY: Startup serializes acquisition. The logger borrows only the
    // matching static format and initialized words for this synchronous call.
    unsafe {
        init(
            channel,
            revision,
            prepare,
            ethernet,
            pectin_kernel_iokit::log_words,
        )
    }
}

/// # Safety
/// Serialize initial acquisition without reentry. The first caller publishes
/// the permanent record before later users can acquire a shared reference.
pub(crate) unsafe fn initialize(
    collect: impl FnOnce(&mut HardwareInputs),
    report: impl FnOnce(&CStr, &[u64]),
) -> &'static BoardKeys {
    if READY.load(Ordering::Acquire) {
        let keys = &raw const KEYS;
        // SAFETY: Release publication precedes this read and no later writes occur.
        return unsafe { (&*keys).assume_init_ref() };
    }
    let mut input = HardwareInputs::default();
    collect(&mut input);
    let cache = &raw mut KEYS;
    // SAFETY: Only this serial startup operation initializes the static.
    // It becomes immutable before the first log or return, even on failure.
    let storage = unsafe { &mut *cache };
    let (ok, keys) = identity::derive_keys(&input, storage);
    erase::inputs(&mut input);
    READY.store(true, Ordering::Release);
    if ok {
        let source = if keys.source == identity::BOARD_OTP {
            c"board-otp"
        } else {
            c"board-identity"
        };
        let serial = if keys.has_serial { c"ok" } else { c"absent" };
        let args = [
            source.as_ptr() as u64,
            keys.board_rev.into(),
            serial.as_ptr() as u64,
        ];
        report(
            c"[pectin:keystore] board identity ready (uid=%s rev=0x%08x serial=%s)\n",
            &args,
        );
    } else {
        report(
            c"[pectin:keystore] board identity unavailable: UID0 disabled, keystore volatile\n",
            &[],
        );
    }
    keys
}
