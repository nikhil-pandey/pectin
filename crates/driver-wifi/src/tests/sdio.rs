//! Bus cases from test_wifi_sdio.cpp and test_wifi_sdio_link.cpp at 9d60886b.
#![forbid(unsafe_code)]

use crate::sdio::{
    CisInfo, Cores, cis, clock, cores, ddr50, direct, extended, functions, matches, voltage,
};
use core::cell::Cell;

const MAX_ADDRESS: u32 = 0x1ffff;

#[test]
fn cmd5_ocr() {
    // R4 recorded on the BCM2712 C0 Pi 5. NF=3, MP=0, C=0.
    assert_eq!(functions(0x30ff_ff00), 3);
    assert_eq!(voltage(0x30ff_ff00), 0x0030_0000);
    assert_eq!(voltage(0x2030_0000), 0x0030_0000);
    assert_eq!(voltage(0x7030_0000), 0x0030_0000);
    assert_eq!(voltage(0), 0);
    assert_eq!(voltage(0x1030_0000), 0);
    assert_eq!(voltage(0x3830_0000), 0); // SD memory present.
    assert_eq!(voltage(0x3004_0000), 0); // No 3.3 V overlap.
}

#[test]
fn ddr50_support_and_link_clock() {
    assert!(ddr50(0x43, 0x04));
    assert!(ddr50(0x43, 0x07));
    assert!(!ddr50(0x43, 0x03)); // SDR50 and SDR104 only.
    assert!(!ddr50(0x32, 0x04)); // UHS is reserved before CCCR 3.00.

    // The simulated 200 MHz host keeps the 400 kHz divisor until the speed
    // change and then switches to 50 MHz. The link fixture checks the order.
    assert_eq!((clock(200_000_000, 400_000) >> 8) & 0xff, 250);
    assert_eq!((clock(200_000_000, 50_000_000) >> 8) & 0xff, 2);
}

#[test]
fn direct_command_fields() {
    assert_eq!(direct(true, 1, 0x1000a, 0x80, true), Some(0x9a00_1480));
    assert_eq!(direct(false, 0, 0x110, 0xff, false), Some(0x0002_2000));
    assert_eq!(direct(false, 0, 0, 0, true), None);
    assert_eq!(direct(false, 8, 0, 0, false), None);
    assert_eq!(direct(true, 1, 0x20000, 0, false), None);
}

// CMD53 cases from test_wifi_sdio.cpp. Decode fields independently of the encoder.
#[test]
fn extended_command_fields() {
    const READ: bool = false;
    const WRITE: bool = true;
    const FIXED: bool = false;
    const INCREMENT: bool = true;
    const BYTES: bool = false;
    const BLOCKS: bool = true;

    assert_eq!(
        extended(READ, 1, 0x8000, INCREMENT, BYTES, 4, 0),
        Some(0x1500_0004)
    );
    assert_eq!(
        extended(WRITE, 2, 0x8000, FIXED, BLOCKS, 2, 512),
        Some(0xa900_0002)
    );
    assert_eq!(
        extended(READ, 2, 0, FIXED, BYTES, 512, 0),
        Some(0x2000_0000)
    );
    assert!(extended(READ, 1, MAX_ADDRESS, INCREMENT, BYTES, 1, 0).is_some());
    assert!(extended(READ, 1, MAX_ADDRESS, INCREMENT, BYTES, 2, 0).is_none());
    assert!(extended(READ, 1, MAX_ADDRESS, FIXED, BLOCKS, 511, 512).is_some());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 512, 512).is_none());
    assert!(extended(READ, 1, 0, FIXED, BYTES, 0, 0).is_none());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 1, 0).is_none());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 1, 2049).is_none());
    assert!(extended(READ, 9, 0, FIXED, BYTES, 2, 0).is_none());

    for function in 0..=7 {
        for count in 1..=512 {
            for increment in [FIXED, INCREMENT] {
                let address = (function << 10) | count;
                let arg = extended(WRITE, function, address, increment, BYTES, count, 0).unwrap();
                assert_eq!(arg >> 31, 1);
                assert_eq!((arg >> 28) & 7, function);
                assert_eq!((arg >> 27) & 1, 0);
                assert_eq!((arg >> 26) & 1, u32::from(increment));
                assert_eq!((arg >> 9) & MAX_ADDRESS, address);
                assert_eq!(arg & 511, count % 512);
            }
        }
    }
}

// The card supplies the three little-endian pointer bytes before the first tuple.
fn read_cis_into(
    start: u32,
    function: u32,
    info: &mut CisInfo,
    mut read: impl FnMut(u32) -> Option<u8>,
) -> Option<()> {
    let mut index = 0;
    let mut pointer = u32::MAX;
    let result = cis(function, &mut pointer, info, |argument| {
        let address = (argument >> 9) & MAX_ADDRESS;
        assert_eq!(argument, address << 9);
        if index < 3 {
            assert_eq!(address, function * 0x100 + 9 + index);
            let value = (start >> (index * 8)) & 0xff;
            index += 1;
            return Some(value);
        }
        read(address).map(u32::from)
    });
    assert_eq!(pointer, start);
    result
}

fn read_cis(start: u32, function: u32, read: impl FnMut(u32) -> Option<u8>) -> Option<CisInfo> {
    let mut info = CisInfo::default();
    read_cis_into(start, function, &mut info, read)?;
    Some(info)
}

fn parse_cis(bytes: &[u8], function: u32) -> Option<CisInfo> {
    read_cis(1, function, |address| {
        bytes.get((address - 1) as usize).copied()
    })
}

#[test]
fn cis_tuples() {
    // Truncated MANFID reports its pointer but leaves the old block size intact.
    let mut previous = CisInfo {
        block_size: 75,
        ..CisInfo::default()
    };
    let truncated = [0x20, 4, 0, 0];
    assert!(
        read_cis_into(1, 0, &mut previous, |address| truncated
            .get(address.checked_sub(1)? as usize)
            .copied())
        .is_none()
    );
    assert_eq!(previous.block_size, 75);

    let common = [
        0, 0x81, 1, 42, 0x20, 4, 0xd0, 2, 0xbf, 0xa9, 0x22, 4, 0, 0x40, 0, 0x32, 0xff,
    ];
    let info = parse_cis(&common, 0).unwrap();
    assert!(info.has_identity);
    assert_eq!(
        (info.vendor, info.device, info.block_size),
        (0x02d0, 0xa9bf, 64)
    );

    let mut function = [0; 45];
    function[..3].copy_from_slice(&[0x22, 42, 1]);
    function[2 + 13] = 2;
    function[44] = 0xff;
    let info = parse_cis(&function, 2).unwrap();
    assert!(!info.has_identity && info.block_size == 512);
    let info = parse_cis(&[0x81, 0xff], 0).unwrap();
    assert!(!info.has_identity && info.block_size == 0);

    // The native fixture also checks that a failed read leaves the output untouched.
    assert!(parse_cis(&[0x20, 4, 0, 0], 0).is_none());
    assert!(parse_cis(&[0x22, 3, 0, 0x40, 0, 0xff, 0, 0], 0).is_none());
    let conflicting = [
        0x20, 4, 0xd0, 2, 0xbf, 0xa9, 0x20, 4, 0xd0, 2, 0x45, 0x43, 0xff,
    ];
    assert!(parse_cis(&conflicting, 2).is_none());
    assert!(parse_cis(&[0; 1024], 2).is_none());
    assert!(read_cis(MAX_ADDRESS, 0, |_| Some(0x22)).is_none());
}

#[test]
fn cyw43455_identity() {
    // The Pi 5 reports different common and F2 MANFIDs.
    let common = CisInfo {
        vendor: 0x02d0,
        device: 0xa9a6,
        block_size: 0,
        has_identity: true,
    };
    let function1 = CisInfo {
        device: 0x4345,
        block_size: 64,
        ..common
    };
    let function2 = CisInfo {
        block_size: 512,
        ..function1
    };
    assert!(matches(&common, &function1, &function2));

    let mut other = CisInfo {
        device: 0xa9bf,
        ..function2
    };
    assert!(matches(&common, &function1, &other));
    other.device = 0xa9a6;
    assert!(!matches(&common, &function1, &other));
    assert!(!matches(&function2, &function1, &other));
    other.has_identity = false;
    assert!(!matches(&common, &function1, &other));
    assert!(matches(&function2, &function1, &other));
    let other = CisInfo {
        vendor: 0x04b4,
        ..function2
    };
    assert!(!matches(&common, &function1, &other));
    let short_function2 = CisInfo {
        block_size: 511,
        ..function2
    };
    assert!(!matches(&common, &function1, &short_function2));
    let short_function1 = CisInfo {
        block_size: 63,
        ..function1
    };
    assert!(!matches(&common, &short_function1, &function2));
}

// Reconstruct the word address from the CMD52 writes and CMD53 argument,
// independently of the window cached by the driver.
fn read_wlan_cores(
    erom: u32,
    found: &mut Cores,
    mut read: impl FnMut(u32) -> Option<u32>,
) -> Option<()> {
    let card_window = Cell::new(0);
    let index = Cell::new(0);
    let mut next = erom;
    let mut window = u32::MAX;
    cores(
        found,
        &mut window,
        erom,
        &mut (),
        |_, argument| {
            let byte = index.get();
            assert!(byte < 3);
            assert_eq!(argument & !0xff, 0x9000_0000 | ((0x1000a + byte) << 9));
            card_window.set(card_window.get() | ((argument & 0xff) << (8 + 8 * byte)));
            index.set(byte + 1);
            Some(0)
        },
        |_, plan| {
            assert_eq!(index.get(), 3);
            assert_eq!((plan.blocks, plan.block_size, plan.mode), (1, 4, 0x10));
            let offset = (plan.argument >> 9) & 0x7fff;
            assert_eq!(plan.argument, 0x1400_0004 | ((0x8000 | offset) << 9));
            let address = card_window.get() | offset;
            assert_eq!(address, next);
            next += 4;
            read(address).map(u32::to_le_bytes)
        },
    )
}

#[test]
fn backplane_rom() {
    const EROM: u32 = 0x1810_0000;
    let mut rom = [
        0x0008_3e01,
        0x0a00_0001,
        3,
        0x1800_2005,
        0x1810_20c5, // CR4, master wrapper
        0x0008_2901,
        0x1800_0001,
        0x1800_4005,
        0x1810_4085, // SDIO, slave wrapper
        0x0008_1201,
        0x1500_0001,
        3,
        0x1800_1005,
        0x1810_10c5, // D11, master wrapper
        0x1800_503d,
        0xf,
        0x1000,
        0xf, // skip 64-bit address and explicit size
    ];
    let discover = |rom: &[u32], erom, out: &mut Cores| {
        read_wlan_cores(erom, out, |address| {
            rom.get(((address - EROM) / 4) as usize).copied()
        })
    };
    let mut found = Cores::default();
    discover(&rom, EROM, &mut found).unwrap();
    assert_eq!(found.arm_cr4.registers, 0x1800_2000);
    assert_eq!(found.arm_cr4.wrapper, 0x1810_2000);
    assert_eq!(found.arm_cr4.revision, 10);
    assert_eq!(found.sdio.registers, 0x1800_4000);
    assert_eq!(found.sdio.wrapper, 0x1810_4000);
    assert_eq!(found.sdio.revision, 24);
    assert_eq!(found.d11_count, 1);
    assert_eq!(found.d11[0].wrapper, 0x1810_1000);
    assert_eq!(found.d11[0].revision, 21);

    assert!(discover(&rom, EROM + 1, &mut found).is_none());
    assert!(discover(&rom, 0x1900_0000 - 4, &mut found).is_none());
    rom[17] = 0;
    assert!(discover(&rom, EROM, &mut found).is_none());
    rom[17] = 0xf;
    rom[1] = 5;
    assert!(discover(&rom, EROM, &mut found).is_none());
    rom[1] = 0x0a00_0001;
    rom[8] = 0x1900_4085;
    assert!(discover(&rom, EROM, &mut found).is_none());

    assert_eq!(found.sdio.wrapper, 0x1810_4000);
    let mut reads = 0;
    let result = read_wlan_cores(EROM, &mut found, |_| {
        reads += 1;
        Some(0)
    });
    assert!(result.is_none());
    assert_eq!(reads, 1024);
}
