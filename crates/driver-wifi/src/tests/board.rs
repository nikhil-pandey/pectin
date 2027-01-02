//! Board configuration cases from tests/wifi/test_wifi_sdio.cpp at 0666e381.

use crate::ffi::copied_board_mac;
use crate::firmware::{NVRAM_MAX, board_mac, nvram};
use crate::station_ffi::ByteView;
use core::mem::MaybeUninit;
use pectin_platform_firmware::property;
use std::{env, fs};

const BOARD: [u8; 6] = [0x02, 0x50, 0x34, 0x55, 0, 1];

#[test]
#[ignore = "requires a local Pi firmware tree via tests/wifi.sh"]
#[allow(unsafe_code, reason = "Exercise the native null tree guard")]
fn firmware_tree() {
    let path = env::var_os("PECTIN_WIFI_DTB").expect("firmware tree path");
    let mut tree = fs::read(path).expect("read firmware tree");
    assert_eq!(board_mac(&tree), Some(BOARD));
    assert_eq!(board_mac(&tree[..tree.len() - 1]), None);
    let missing = ByteView::new(core::ptr::null(), tree.len());
    // SAFETY: The borrowed-copy adapter accepts a null pointer for a missing tree.
    assert_eq!(unsafe { copied_board_mac(missing) }, None);

    let alias = property(&tree, b"/aliases", b"wifi0").unwrap();
    assert!(alias.len() > 1);
    let node = alias.strip_suffix(&[0]).unwrap();
    let value = property(&tree, node, b"local-mac-address").unwrap();
    assert_eq!(value.len(), BOARD.len());
    assert!(property(&tree, b"/aliasesx", b"wifi0").is_none());
    assert!(property(&tree, b"/aliases", b"wifi").is_none());

    // Both borrowed properties refer to the same mutable fixture.
    let address = value.as_ptr().addr() - tree.as_ptr().addr();
    let alias = alias.as_ptr().addr() - tree.as_ptr().addr();
    tree[address] |= 1;
    assert_eq!(board_mac(&tree), None);
    tree[address..address + BOARD.len()].fill(0);
    assert_eq!(board_mac(&tree), None);
    tree[alias] = b':';
    assert_eq!(board_mac(&tree), None);
}

#[allow(
    unsafe_code,
    reason = "Inspect the initialized prefix of the native scratch buffer"
)]
fn pack<'a>(out: &'a mut [MaybeUninit<u8>], input: &[u8]) -> Option<&'a [u8]> {
    let length = nvram(out, input, &BOARD)? as usize;
    // SAFETY: A successful pack initializes all returned entries, padding and the final token.
    Some(unsafe { out[..length].assume_init_ref() })
}

fn check_nvram(calibration: Option<&[u8]>) {
    let mut result = [MaybeUninit::new(0); NVRAM_MAX];
    let input = b"# heading\r\n\tmacaddr=00:00:00:00:00:00\r\nx=ab#comment\r\nx=cd\r\n";
    // Include the C++ literal's terminating NUL in addition to the final entry's NUL.
    let expected = b"macaddr=02:50:34:55:00:01\0x=ab\0x=cd\0\0";
    let packed = pack(&mut result, input).unwrap();
    let size = packed.len();
    assert!(size >= expected.len() + 4 && size.is_multiple_of(4));
    assert!(packed.starts_with(expected));
    let words = ((size - 4) / 4) as u32;
    assert_eq!(
        u32::from_le_bytes(*packed.last_chunk().unwrap()),
        (!words << 16) | words
    );
    assert!(pack(&mut result[..size - 1], input).is_none());
    assert!(pack(&mut result, b"key=value").is_none());
    assert!(pack(&mut result, b"macaddr=x\nmacaddr=y").is_none());
    assert!(pack(&mut result, b"macaddr=x\nbad token").is_none());
    assert!(nvram(&mut result, input, &[0; 6]).is_none());

    let Some(calibration) = calibration else {
        return;
    };
    let packed = pack(&mut result, calibration).unwrap();
    assert!(!packed.is_empty() && packed.len().is_multiple_of(4));
    let mut replacement = false;
    let mut btc_modes = 0;
    for entry in packed[..packed.len() - 4].split(|&byte| byte == 0) {
        if entry.is_empty() {
            break;
        }
        assert_ne!(entry, b"macaddr=b8:27:eb:74:f2:6c");
        replacement |= entry == b"macaddr=02:50:34:55:00:01";
        if entry.starts_with(b"btc_mode=") {
            btc_modes += 1;
        }
    }
    assert!(replacement && btc_modes >= 2);
}

#[test]
fn single_board_nvram() {
    check_nvram(None);
}

#[test]
#[ignore = "requires local Pi calibration data via tests/wifi.sh"]
fn calibration_file() {
    let path = env::var_os("PECTIN_WIFI_NVRAM").expect("NVRAM file path");
    check_nvram(Some(&fs::read(path).expect("read NVRAM file")));
}
