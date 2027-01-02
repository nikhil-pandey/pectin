//! Board identity, metadata check and UID0 derivation from kernel/runtime/keystore_identity.hpp at f64185cc.
#![forbid(unsafe_code)]

use crate::erase;
use crate::sha256::Sha256;
use core::mem::MaybeUninit;

#[cfg(test)]
mod tests;

const IDENTITY_TAG: &[u8] = b"pectin-nv-identity-v1";
const KEY_CHECK_TAG: &[u8] = b"pectin-nv-keycheck-v1";
const UID_TAG: &[u8] = b"pectin-uid-v1";

const BOARD_IDENTITY: u8 = 1;
const BOARD_OTP: u8 = 2;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct HardwareInputs {
    pub has_mac: bool,
    pub mac: [u8; 6],
    pub has_serial: bool,
    pub serial: u64,
    pub board_rev: u32,
    pub has_otp_key: bool,
    pub otp_key: [u8; 32],
}

// Keep the two padding ranges explicit. The original fixture compares
// the complete 92-byte output, including the bytes cleared around fields.
#[repr(C)]
#[cfg_attr(test, derive(PartialEq))]
pub struct BoardKeys {
    pub source: u8,
    before_revision: [u8; 3],
    pub board_rev: u32,
    pub has_serial: bool,
    pub identity: [u8; 32],
    pub key_check: [u8; 16],
    pub uid_key: [u8; 32],
    trailing: [u8; 3],
}

fn all_zero(bytes: &[u8]) -> bool {
    bytes.iter().fold(0, |acc, byte| acc | byte) == 0
}

// The freestanding memcpy for the 16-byte check uses XNU's reserved x18.
#[inline(never)]
fn copy_field(destination: &mut [u8], source: &[u8]) {
    for (index, &byte) in source.iter().enumerate() {
        if let Some(slot) = destination.get_mut(index) {
            *slot = byte;
        }
    }
}

/// Initialize the complete cache before checking the inputs, including on
/// failure. Return a borrow so the caller never needs a second key copy.
pub fn derive_keys<'out>(
    input: &HardwareInputs,
    storage: &'out mut MaybeUninit<BoardKeys>,
) -> (bool, &'out BoardKeys) {
    let out = erase::initialize_keys(storage);
    let mac_ok = input.has_mac && !all_zero(&input.mac);
    let serial_ok = input.has_serial && input.serial != 0;
    if !mac_ok && !serial_ok {
        return (false, out);
    }

    let mut id_input = [0; 18];
    if mac_ok {
        copy_field(&mut id_input[..6], &input.mac);
    }
    copy_field(&mut id_input[6..10], &input.board_rev.to_le_bytes());
    if serial_ok {
        copy_field(&mut id_input[10..], &input.serial.to_le_bytes());
    }

    let mut identity = Sha256::new();
    identity.update(IDENTITY_TAG);
    identity.update(&id_input);
    identity.finish(&mut out.identity);

    let otp_ok = input.has_otp_key && !all_zero(&input.otp_key);
    out.source = if otp_ok { BOARD_OTP } else { BOARD_IDENTITY };
    out.board_rev = input.board_rev;
    out.has_serial = serial_ok;

    // The unencrypted metadata identifies the tier without incorporating the OTP key.
    let tier = [out.source];
    let mut check = [0; 32];
    let mut key_check = Sha256::new();
    key_check.update(KEY_CHECK_TAG);
    key_check.update(&tier);
    key_check.update(&out.identity);
    key_check.finish(&mut check);
    copy_field(&mut out.key_check, &check[..16]);

    let mut uid = Sha256::new();
    uid.update(UID_TAG);
    uid.update(&tier);
    if otp_ok {
        uid.update(&input.otp_key);
    }
    uid.update(&out.identity);
    uid.finish(&mut out.uid_key);

    erase::bytes(&mut check);
    erase::bytes(&mut id_input);
    (true, out)
}
