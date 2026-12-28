//! Synchronous, non-owning identity calls declared in native/identity.hpp.

use core::mem::{align_of, offset_of, size_of};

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
/// Lend initialized, aligned hardware inputs immutably and a separate zeroed,
/// aligned key cache exclusively for this call. The caller owns and erases the inputs.
// SAFETY: keystore_identity.cpp keeps its stack inputs separate from the static
// cache. The adapter clears the cache before lending it, even for missing inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_derive_keys(
    input: &HardwareInputs,
    out: &mut BoardKeys,
) -> bool {
    identity::derive_keys(input, out)
}

#[cfg(not(target_os = "none"))]
mod host {
    use core::mem::{MaybeUninit, align_of, offset_of, size_of};
    use core::slice;

    use crate::sha256::Sha256;

    const _: () = {
        assert!(size_of::<Sha256>() == 112 && align_of::<Sha256>() == 8);
        assert!(offset_of!(Sha256, h) == 0 && offset_of!(Sha256, buf) == 32);
        assert!(offset_of!(Sha256, total) == 96 && offset_of!(Sha256, fill) == 104);
    };

    /// # Safety
    /// Lend aligned, exclusively writable storage for one SHA-256 state.
    // SAFETY: The host fixture supplies a local state and initializes it before use.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn pectin_keystore_sha256_init(state: &mut MaybeUninit<Sha256>) {
        state.write(Sha256::new());
    }

    /// # Safety
    /// Lend an initialized state exclusively and a separate, immutable allocation
    /// with len initialized bytes (at most isize::MAX) if len is nonzero.
    // SAFETY: The host vector passes a string and its byte length, disjoint from the state.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn pectin_keystore_sha256_update(
        state: &mut Sha256,
        bytes: *const u8,
        len: usize,
    ) {
        if len != 0 {
            // SAFETY: The borrowed string spans len bytes. The call retains no pointer.
            state.update(unsafe { slice::from_raw_parts(bytes, len) });
        }
    }

    /// # Safety
    /// Exclusively lend the initialized state and a separate writable 32-byte output.
    // SAFETY: The host vector supplies a separate digest array which may be uninitialized.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn pectin_keystore_sha256_final(
        state: &mut Sha256,
        out: &mut MaybeUninit<[u8; 32]>,
    ) {
        state.finish(out.write([0; 32]));
    }
}
