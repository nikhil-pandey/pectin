//! In-memory GPT recovery from drivers/storage/sdhci/card_layout.hpp at fa7c578.
#![forbid(unsafe_code)]

const SECTOR: usize = 512;
const PREFIX: usize = 34;
const BACKUP: usize = 33;
const ENTRIES: usize = (BACKUP - 1) * SECTOR;
pub type Snapshot = [u8; (PREFIX + BACKUP) * SECTOR];

pub fn checksum(data: &[u8]) -> u32 {
    // Reflected CRC-32, one nibble per lookup.
    const STEP: [u32; 16] = [
        0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac, 0x76dc4190, 0x6b6b51f4, 0x4db26158,
        0x5005713c, 0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c, 0x9b64c2b0, 0x86d3d2d4,
        0xa00ae278, 0xbdbdf21c,
    ];
    let mut value = u32::MAX;
    for &byte in data {
        value ^= u32::from(byte);
        value = (value >> 4) ^ STEP[(value & 15) as usize];
        value = (value >> 4) ^ STEP[(value & 15) as usize];
    }
    !value
}

pub fn backup(front: &[u8; 2 * SECTOR], blocks: u64) -> bool {
    blocks > (PREFIX + BACKUP) as u64 && front.iter().all(|&byte| byte == 0)
}

// The native caller passes the backup table geometry from storage::gpt::Table::parse.
// Keep scratch mutations on failure, but never synthesize or change a partition entry.
pub fn reconstruct(data: &mut Snapshot, blocks: u64, start: u64, count: u32, width: u32) -> bool {
    let (front, tail) = data.split_at_mut(PREFIX * SECTOR);
    let (entries, header) = tail.split_at_mut(ENTRIES);
    // GPT fields are naturally spaced within the header even on an unaligned medium.
    let (words, _) = header.as_chunks::<4>();
    let (longs, _) = header.as_chunks::<8>();
    let size = u32::from_le_bytes(words[12 / 4]) as usize;
    if blocks <= (PREFIX + BACKUP) as u64
        || start != blocks - BACKUP as u64
        || !(92..=SECTOR).contains(&size)
        || !width.is_power_of_two()
        || u64::from(width) * u64::from(count) != ENTRIES as u64
        || u64::from_le_bytes(longs[24 / 8]) != blocks - 1
        || u64::from_le_bytes(longs[32 / 8]) != 1
    {
        return false;
    }
    let first = u64::from_le_bytes(longs[40 / 8]);
    let last = u64::from_le_bytes(longs[48 / 8]);
    if first < PREFIX as u64 || first > last || last >= start {
        return false;
    }
    let expected = u32::from_le_bytes(words[16 / 4]);
    let entries_crc = u32::from_le_bytes(words[88 / 4]);
    header[16..20].fill(0);
    if checksum(&header[..size]) != expected || checksum(entries) != entries_crc {
        return false;
    }
    for (primary, backup) in front[2 * SECTOR..].iter().zip(entries) {
        if primary != backup {
            return false;
        }
    }

    // Populate the protective MBR and put the verified backup header into the primary role.
    let record = &mut front[446..462];
    record[2] = 2;
    record[4..8].copy_from_slice(&[0xee, 0xff, 0xff, 0xff]);
    record[8..12].copy_from_slice(&1u32.to_le_bytes());
    let length = (blocks - 1).min(u64::from(u32::MAX)) as u32;
    record[12..16].copy_from_slice(&length.to_le_bytes());
    front[510..512].copy_from_slice(&0xaa55u16.to_le_bytes());
    header[24..32].copy_from_slice(&1u64.to_le_bytes());
    header[32..40].copy_from_slice(&(blocks - 1).to_le_bytes());
    header[72..80].copy_from_slice(&2u64.to_le_bytes());
    let crc = checksum(&header[..size]);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    // The native adapter copies this complete sector to the primary slot.
    true
}
