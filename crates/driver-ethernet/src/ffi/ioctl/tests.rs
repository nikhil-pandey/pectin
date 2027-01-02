//! Darwin interface cases from tests/drivers/ethernet_interface_test.cpp at 18b1e532.
use super::sdk::*;
use super::{mtu, report};
use crate::gem::Mode;
use crate::interface::{Operation, changes, decode};
use core::ptr;

const ADVERTISED: [i32; 5] = [
    IFM_ETHER | IFM_AUTO,
    IFM_ETHER | IFM_NONE,
    IFM_ETHER | IFM_1000_T | IFM_FDX | IFM_FLOW,
    IFM_ETHER | IFM_100_TX | IFM_FDX | IFM_FLOW,
    IFM_ETHER | IFM_10_T | IFM_FDX,
];

fn read(bytes: &[u8], offset: usize) -> i32 {
    i32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn requests() {
    for command in [SIOCGIFMEDIA, SIOCGIFXMEDIA] {
        assert_eq!(decode(command).pointer_offset as usize, LIST_OFFSET);
    }
    assert!(matches!(
        decode(SIOCSIFLLADDR).operation,
        Operation::Address
    ));
    assert!(matches!(decode(SIOCSIFFLAGS).operation, Operation::Flags));
    assert!(matches!(decode(SIOCSIFMTU).operation, Operation::Mtu));
    for command in [SIOCSIFMEDIA, SIOCADDMULTI, SIOCDELMULTI] {
        assert!(matches!(decode(command).operation, Operation::Acknowledge));
    }
    for command in [SIOCGIFMTU, 0xc02d_6938, 0xc028_6948, 0x1_c02c_6938] {
        assert!(matches!(decode(command).operation, Operation::Delegate));
    }
}

#[test]
fn packed_media_lists() {
    let cases = [
        (SIOCGIFMEDIA, LIST_OFFSET, 8),
        (SIOCGIFXMEDIA, LIST_OFFSET, 8),
        (0xc028_6938, 36, 4),
        (0xc030_6938, 40, 8),
        (0xc030_6948, 40, 8),
    ];
    let link = Mode {
        mbps: 1000,
        full: true,
    };
    for (command, offset, width) in cases {
        let request = decode(command);
        for capacity in -1i32..=6 {
            let mut bytes = [0x56; 49];
            let raw = &mut bytes[1..];
            let address: u64 = if width == 4 {
                0x9234_5678
            } else {
                0x123_4567_89ab
            };
            raw[32..36].copy_from_slice(&capacity.to_ne_bytes());
            let input = &address.to_ne_bytes()[..width];
            raw[offset..offset + width].copy_from_slice(input);
            let mut calls = 0;
            // SAFETY: The 48 bytes after the sentinel cover every layout.
            // The synthetic user address is only compared by the closure.
            let error = unsafe {
                report(
                    &request,
                    raw.as_mut_ptr(),
                    true,
                    link,
                    |words, destination| {
                        calls += 1;
                        assert_eq!(destination, address);
                        assert_eq!(words, &ADVERTISED[..capacity.min(5) as usize]);
                        0
                    },
                )
            };
            let expected = match capacity {
                -1 => EINVAL,
                1..=4 => E2BIG,
                _ => 0,
            };
            assert_eq!(error, expected);
            assert_eq!(calls, i32::from(capacity > 0));
            if capacity < 0 {
                continue;
            }
            assert_eq!(read(raw, 24), IFM_AVALID | IFM_ACTIVE);
            assert_eq!(read(raw, 20), 0);
            assert_eq!(read(raw, 28), ADVERTISED[2]);
            assert_eq!(read(raw, 16), ADVERTISED[0]);
            assert_eq!(read(raw, 32), 5);
            assert_eq!(raw[15], 0x56);
            assert_eq!(&raw[offset..offset + width], input);
            assert_eq!(bytes[0], 0x56);
        }
    }
}

#[test]
fn media_faults() {
    let request = decode(SIOCGIFMEDIA);
    let fault = |_: &[i32], _: u64| EFAULT;
    let down = Mode {
        mbps: 0,
        full: false,
    };
    let mut output = [0u8; 44];
    // SAFETY: Null is handled before access. The remaining calls lend the
    // fully initialized Darwin record, and the fault stub reads no user data.
    unsafe {
        assert_eq!(
            report(&request, ptr::null_mut(), false, down, fault),
            EINVAL
        );
        assert_eq!(report(&request, output.as_mut_ptr(), false, down, fault), 0);
        assert_eq!(read(&output, 28), ADVERTISED[1]);
        assert_eq!(read(&output, 24), IFM_AVALID);
        output[32..36].copy_from_slice(&1i32.to_ne_bytes());
        let half = Mode {
            mbps: 100,
            full: false,
        };
        assert_eq!(
            report(&request, output.as_mut_ptr(), true, half, fault),
            E2BIG
        );
        assert_eq!(read(&output, 28), IFM_ETHER | IFM_100_TX | IFM_HDX);
        output[32..36].copy_from_slice(&1i32.to_ne_bytes());
        let mut value = 0i32;
        output[LIST_OFFSET..].copy_from_slice(&(&raw mut value).addr().to_ne_bytes());
        let full = Mode {
            mbps: 10,
            full: true,
        };
        assert_eq!(
            report(&request, output.as_mut_ptr(), true, full, fault),
            EFAULT
        );
        assert_eq!(read(&output, 28), IFM_ETHER | IFM_10_T | IFM_FDX | IFM_FLOW);
    }
}

#[test]
fn mtu_and_flags() {
    let mut request = [0u8; 32];
    // SAFETY: Null is rejected before accessing the packed request.
    assert_eq!(unsafe { mtu(ptr::null()) }, 0);
    for size in -1i32..=1501 {
        request[MTU_OFFSET..MTU_OFFSET + 4].copy_from_slice(&size.to_ne_bytes());
        let expected = if (68..=1500).contains(&size) {
            size as u32
        } else {
            0
        };
        // SAFETY: This ifreq has an initialized MTU at the SDK offset.
        assert_eq!(unsafe { mtu(request.as_ptr()) }, expected);
    }
    for bits in 0..16 {
        let running = bits & 1 != 0;
        let all = bits & 2 != 0;
        let up = bits & 4 != 0;
        let promisc = bits & 8 != 0;
        let flags =
            IFF_RUNNING | if up { IFF_UP } else { 0 } | if promisc { IFF_PROMISC } else { 0 };
        let update = changes(running, all, flags);
        assert_eq!(update.engine, running != up);
        assert_eq!(update.filter, all != promisc);
        assert_eq!((update.running, update.promiscuous), (up, promisc));
    }
}
