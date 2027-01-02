//! Identity workload from tests/drivers/keystore_identity_test.cpp at f64185cc.
//! The original SHA-256 known answers live in sha256.rs.

use super::{BoardKeys, HardwareInputs, derive_keys};
use core::mem::MaybeUninit;

const MAC: [u8; 6] = [0x88, 0xa2, 0x9e, 0x7a, 0x05, 0xc6];
const BOARD_IDENTITY: u8 = 1;
const BOARD_OTP: u8 = 2;

fn stock() -> HardwareInputs {
    HardwareInputs {
        has_mac: true,
        mac: MAC,
        has_serial: true,
        serial: 0x1000_0000_fb95_848f,
        board_rev: 0xe04190,
        ..HardwareInputs::default()
    }
}

fn derive<'out>(
    input: &HardwareInputs,
    output: &'out mut MaybeUninit<BoardKeys>,
) -> &'out BoardKeys {
    let (ok, keys) = derive_keys(input, output);
    assert!(ok);
    keys
}

#[test]
fn board_identity() {
    // Preserve the prefilled output case without constructing an invalid bool.
    let mut dirty = MaybeUninit::new(BoardKeys {
        source: 0xaa,
        before_revision: [0xaa; 3],
        board_rev: 0xaaaa_aaaa,
        has_serial: true,
        identity: [0xaa; 32],
        key_check: [0xaa; 16],
        uid_key: [0xaa; 32],
        trailing: [0xaa; 3],
    });
    let (ok, missing) = derive_keys(&HardwareInputs::default(), &mut dirty);
    assert!(!ok);
    assert_eq!(missing.source, 0);
    assert_eq!(missing.uid_key, [0; 32]);
    assert_eq!(missing.identity, [0; 32]);
    assert_eq!(missing.key_check, [0; 16]);

    let mut first = MaybeUninit::uninit();
    let mut second = MaybeUninit::uninit();
    let base = derive(&stock(), &mut first);
    assert_eq!(base.source, BOARD_IDENTITY);
    assert_eq!(base.board_rev, 0xe04190);
    assert!(base.has_serial);
    assert!(base.uid_key != [0; 32]);
    assert!(base == derive(&stock(), &mut second));

    let blank = HardwareInputs {
        has_otp_key: true,
        ..stock()
    };
    let same = derive(&blank, &mut second);
    assert_eq!(same.source, BOARD_IDENTITY);
    assert!(same == base);

    let mut changed_mac = stock();
    changed_mac.mac[5] ^= 1;
    let mut changed_serial = stock();
    changed_serial.serial ^= 1;
    let changed_revision = HardwareInputs {
        board_rev: 0xd04170,
        ..stock()
    };
    for input in [changed_mac, changed_serial, changed_revision] {
        let other = derive(&input, &mut second);
        assert!(other.identity != base.identity);
        assert!(other.key_check != base.key_check);
        assert!(other.uid_key != base.uid_key);
    }

    let mut provisioned = HardwareInputs {
        has_otp_key: true,
        otp_key: core::array::from_fn(|i| 0x10 + i as u8),
        ..stock()
    };
    let mut third = MaybeUninit::uninit();
    let a = derive(&provisioned, &mut second);
    provisioned.otp_key[0] ^= 0xff;
    let b = derive(&provisioned, &mut third);
    assert_eq!(a.source, BOARD_OTP);
    assert_eq!(b.source, BOARD_OTP);
    assert!(a.identity == base.identity);
    assert!(a.key_check != base.key_check);
    assert!(a.key_check == b.key_check);
    assert!(a.uid_key != base.uid_key);
    assert!(a.uid_key != b.uid_key);

    let serial_only = HardwareInputs {
        has_serial: true,
        serial: 0xdead_beef_1234_5678,
        ..HardwareInputs::default()
    };
    assert_eq!(derive(&serial_only, &mut second).source, BOARD_IDENTITY);
    let mac_only = HardwareInputs {
        has_mac: true,
        mac: MAC,
        ..HardwareInputs::default()
    };
    let keys = derive(&mac_only, &mut second);
    assert_eq!(keys.source, BOARD_IDENTITY);
    assert!(!keys.has_serial);
}
