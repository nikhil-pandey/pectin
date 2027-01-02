//! Board acquisition and cache publication from keystore_identity.cpp at 33de758c.

use core::ffi::c_char;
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
// SAFETY: The native board and the disk fixture pass their respective
// property channels, boot-owned revision and Darwin logging bridge.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_init(
    channel: &Channel,
    revision: *mut u32,
    prepare: extern "C" fn() -> bool,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
    log: Log,
) -> *const BoardKeys {
    if READY.load(Ordering::Acquire) {
        return (&raw const KEYS).cast();
    }
    let mut input = HardwareInputs::default();
    // SAFETY: The first call precedes all services that read the revision.
    let revision = unsafe { &mut *revision };
    board::collect(
        &mut input,
        channel,
        revision,
        || prepare(),
        |address| {
            // SAFETY: The native getter writes at most six bytes synchronously.
            unsafe { ethernet(address.as_mut_ptr()) }
        },
    );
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
        // SAFETY: Two static strings and one revision match the Darwin format.
        unsafe {
            log(
                c"[pectin:keystore] board identity ready (uid=%s rev=0x%08x serial=%s)\n".as_ptr(),
                args.as_ptr(),
                args.len(),
            )
        };
    } else {
        // SAFETY: The fixed diagnostic has no variable arguments.
        unsafe {
            log(
                c"[pectin:keystore] board identity unavailable: UID0 disabled, keystore volatile\n"
                    .as_ptr(),
                core::ptr::null(),
                0,
            )
        };
    }
    keys
}
