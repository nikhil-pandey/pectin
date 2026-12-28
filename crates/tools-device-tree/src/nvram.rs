//! The 26B131 packer's generation-one CHRP v2 bank, from platform/device-tree/nvram.py.

pub const BANK_SIZE: usize = 0x4000;
const COMMON_START: usize = 0x20;
const SYSTEM_START: usize = 0x2000;

fn header(signature: u8, size: usize, name: &[u8]) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[0] = signature;
    bytes[2..4].copy_from_slice(&((size / 16) as u16).to_le_bytes());
    bytes[4..4 + name.len()].copy_from_slice(name);

    // The checksum byte starts at zero. Fold each carry back into the low byte.
    let mut sum: u16 = bytes.iter().copied().map(u16::from).sum();
    while sum > 0xff {
        sum = (sum & 0xff) + (sum >> 8);
    }
    bytes[1] = sum as u8;
    bytes
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut lo, mut hi) = (1, 0);
    for &byte in bytes {
        lo = (lo + u32::from(byte)) % 65521;
        hi = (hi + lo) % 65521;
    }
    (hi << 16) | lo
}

pub fn empty_bank() -> [u8; BANK_SIZE] {
    let mut bank = [0; BANK_SIZE];
    bank[..16].copy_from_slice(&header(0x5a, COMMON_START, b"2nvram"));
    bank[20..24].copy_from_slice(&1u32.to_le_bytes());
    let common = header(0x70, SYSTEM_START - COMMON_START, b"2common");
    let system = header(0x70, BANK_SIZE - SYSTEM_START, b"2system");
    bank[COMMON_START..COMMON_START + 16].copy_from_slice(&common);
    bank[SYSTEM_START..SYSTEM_START + 16].copy_from_slice(&system);
    // Cover generation, padding and both partitions, excluding the checksum itself.
    let checksum = adler32(&bank[20..]);
    bank[16..20].copy_from_slice(&checksum.to_le_bytes());
    bank
}
