//! Board acquisition and cache publication from keystore_identity.cpp at 33de758c.

use core::ffi::{CStr, c_char};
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

type Log = unsafe extern "C" fn(*const c_char, *const u64, usize);

/// # Safety
/// The serial board startup path must complete the first call before AES
/// registration permits concurrent readers. No provider may reenter during
/// acquisition. Lend the revision cache exclusively on that first call and
/// retain the initialized channel and synchronous callbacks for the call.
// SAFETY: The native board supplies a property channel, boot-owned
// revision and the Darwin logging bridge.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_init(
    channel: &Channel,
    revision: *mut u32,
    prepare: extern "C" fn() -> bool,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
    log: Log,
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
    let report = |format: &CStr, args: &[u64]| {
        let data = if args.is_empty() {
            core::ptr::null()
        } else {
            args.as_ptr()
        };
        // SAFETY: The logger consumes the format and argument slice synchronously.
        unsafe { log(format.as_ptr(), data, args.len()) };
    };
    // SAFETY: The native entry requires serialized startup before any readers.
    unsafe { initialize(collect, report) }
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
