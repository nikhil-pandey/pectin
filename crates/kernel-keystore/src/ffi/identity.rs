//! Synchronous, non-owning identity calls declared in native/identity.hpp.

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::identity::{self, BoardKeys, HardwareInputs};

const _: () = {
    assert!(size_of::<HardwareInputs>() == 56 && align_of::<HardwareInputs>() == 8);
    assert!(offset_of!(HardwareInputs, has_mac) == 0 && offset_of!(HardwareInputs, mac) == 1);
    assert!(offset_of!(HardwareInputs, has_serial) == 7 && offset_of!(HardwareInputs, serial) == 8);
    assert!(offset_of!(HardwareInputs, board_rev) == 16);
    assert!(
        offset_of!(HardwareInputs, has_otp_key) == 20 && offset_of!(HardwareInputs, otp_key) == 21
    );

    assert!(size_of::<BoardKeys>() == 92 && align_of::<BoardKeys>() == 4);
    assert!(offset_of!(BoardKeys, source) == 0 && offset_of!(BoardKeys, board_rev) == 4);
    assert!(offset_of!(BoardKeys, has_serial) == 8 && offset_of!(BoardKeys, identity) == 9);
    assert!(offset_of!(BoardKeys, key_check) == 41 && offset_of!(BoardKeys, uid_key) == 57);
};

/// # Safety
/// Lend initialized, aligned hardware inputs immutably and a separate writable,
/// aligned key cache exclusively for this call. The caller owns and erases the inputs.
// SAFETY: keystore_identity.cpp keeps its stack inputs separate from the static
// cache. Rust initializes the whole cache even when no identity is available.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_derive_keys(
    input: &HardwareInputs,
    out: &mut MaybeUninit<BoardKeys>,
) -> bool {
    identity::derive_keys(input, out).0
}
