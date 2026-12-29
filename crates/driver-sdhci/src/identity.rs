//! Card properties and block device strings from sdhci_bcm2712.cpp at fa7c578.
#![forbid(unsafe_code)]

use core::ffi::CStr;

pub fn spec_version(scr0: u8, scr2: u8, scr3: u8) -> &'static CStr {
    match scr0 & 15 {
        2 if scr2 & 0x80 != 0 => match ((scr2 & 3) << 2) | (scr3 >> 6) {
            0 if scr2 & 4 == 0 => c"3.00",
            0 => c"4.xx",
            1 => c"5.xx",
            2 => c"6.xx",
            3 => c"7.xx",
            4 => c"8.xx",
            _ => c"9.xx",
        },
        2 => c"2.00",
        1 => c"1.10",
        _ => c"1.01",
    }
}

pub fn card_type(capacity: u64, sdhc: bool) -> &'static CStr {
    if capacity > 32 << 30 {
        c"SDXC"
    } else if sdhc {
        c"SDHC"
    } else {
        c"SD"
    }
}

#[repr(C)]
pub struct Cid {
    pub serial: u32,
    pub application: u16,
    pub manufacturer: u8,
    pub name: [u8; 6],
    pub revision: [u8; 4],
    pub date: [u8; 8],
}

fn printable(byte: u8) -> bool {
    (0x20..0x7f).contains(&byte)
}

// SDHCI exposes CID[127:8] in RESP[119:0]. SPCardReaderReporter prepends the
// two OID bytes to the product name, so omit the property for non-ASCII OIDs.
pub fn cid(out: &mut Cid, w0: u32, w1: u32, w2: u32, w3: u32) {
    let raw = w2.to_be_bytes().into_iter().chain([(w1 >> 24) as u8]);
    let printable_name = raw.filter(|&byte| printable(byte));
    let mut length = 0;
    for (i, (dest, byte)) in out.name.iter_mut().zip(printable_name).enumerate() {
        *dest = byte;
        if byte != b' ' {
            length = i + 1;
        }
    }
    if let Some(end) = out.name.get_mut(length) {
        *end = 0;
    }
    let major = ((w1 >> 20) & 15) as u8;
    let minor = ((w1 >> 16) & 15) as u8;
    out.revision = if major <= 9 && minor <= 9 {
        [b'0' + major, b'.', b'0' + minor, 0]
    } else {
        [0; 4]
    };
    out.application = if printable((w3 >> 8) as u8) && printable(w3 as u8) {
        w3 as u16
    } else {
        0
    };
    let year = ((w0 >> 4) & 255) as u8;
    let month = (w0 & 15) as u8;
    out.date = if (1..=12).contains(&month) {
        [
            b'2',
            b'0' + year / 100,
            b'0' + year / 10 % 10,
            b'0' + year % 10,
            b'-',
            b'0' + month / 10,
            b'0' + month % 10,
            0,
        ]
    } else {
        [0; 8]
    };
    out.serial = (w1 << 16) | (w0 >> 16);
    out.manufacturer = (w3 >> 16) as u8;
}

pub fn serial(out: &mut [u8; 11], number: u32) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    // The freestanding link must not pull in the slice length panic path.
    out[0] = b'0';
    out[1] = b'x';
    for (index, digit) in out[2..10].iter_mut().enumerate() {
        *digit = HEX[((number >> (28 - 4 * index)) & 15) as usize];
    }
    out[10] = 0;
}

pub fn transport(out: &mut [u8; 48], mode: &[u8], mut mhz: u32, adma: bool) {
    if mhz == 0 {
        return;
    }
    let mut digits = [0u8; 10];
    let mut count = 0;
    for digit in &mut digits {
        *digit = b'0' + (mhz % 10) as u8;
        count += 1;
        mhz /= 10;
        if mhz == 0 {
            break;
        }
    }
    let suffix: &[u8] = if adma { b"MHz ADMA2-64" } else { b"MHz PIO" };
    let text = mode
        .iter()
        .chain(b" ")
        .chain(digits[..count].iter().rev())
        .chain(suffix);
    for (dest, byte) in out[..47].iter_mut().zip(text) {
        *dest = *byte;
    }
    out[(mode.len() + 1 + count + suffix.len()).min(47)] = 0;
}
