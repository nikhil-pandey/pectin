//! GPT recovery from drivers/storage/sdhci/card_layout.hpp at fa7c578 and
//! the synchronous requests in driver-storage/src/ffi/card.rs at 460c128.
#![forbid(unsafe_code)]

use super::{Partitions, SECTOR, Table, prefix, table};

pub const PREFIX: usize = 34;
pub const BACKUP: usize = 33;
const ENTRIES: usize = (BACKUP - 1) * SECTOR;
pub type Snapshot = [u8; (PREFIX + BACKUP) * SECTOR];

#[repr(u32)]
pub enum Repair {
    None,
    Refused,
    Failed,
    Written,
}

pub struct Transfer {
    pub lba: u64,
    pub offset: usize,
    pub count: usize,
    pub read: bool,
}

impl Transfer {
    const READ_PREFIX: Self = Self {
        lba: 0,
        offset: 0,
        count: PREFIX,
        read: true,
    };
    const WRITE_PRIMARY: Self = Self {
        lba: 0,
        offset: 0,
        count: 2,
        read: false,
    };

    fn read_backup(blocks: u64) -> Self {
        Self {
            lba: blocks - BACKUP as u64,
            offset: PREFIX,
            count: BACKUP,
            read: true,
        }
    }

    /// Never expose a gap in the initialized prefix or submit a write
    /// before the full backup and primary entry arrays are available.
    pub fn fits(&self, capacity: usize, initialized: usize) -> bool {
        self.offset <= initialized
            && self.count <= capacity.saturating_sub(self.offset)
            && (self.read || initialized >= PREFIX + BACKUP)
    }
}

/// The controller lends only initialized sectors between completed transfers.
pub trait Card {
    fn transfer(&mut self, request: Transfer) -> bool;
    fn bytes(&mut self) -> &mut [u8];
}

/// Inspect the first 34 sectors under the SD controller lock. Repair is opt-in
/// and requires room for the separate 33-sector backup in the same buffer.
pub fn inspect(
    card: &mut impl Card,
    blocks: u64,
    requested: bool,
    outcome: &mut Repair,
    recorded: Option<&[u8; 16]>,
) -> Partitions {
    *outcome = if requested {
        Repair::Refused
    } else {
        Repair::None
    };
    if blocks < PREFIX as u64 || !card.transfer(Transfer::READ_PREFIX) {
        return Partitions::default();
    }
    if requested
        && let Some(front) = card.bytes().first_chunk()
        && backup(front, blocks)
        && card.transfer(Transfer::read_backup(blocks))
        && let Some(snapshot) = card.bytes().first_chunk_mut()
        && reconstruct(snapshot, blocks)
    {
        *outcome = if card.transfer(Transfer::WRITE_PRIMARY) {
            Repair::Written
        } else {
            Repair::Failed
        };
        // Classify only the bytes read back, even when the write failed.
        if !card.transfer(Transfer::READ_PREFIX) {
            return Partitions::default();
        }
    }
    let front = card.bytes().get(..PREFIX * SECTOR).unwrap_or_default();
    prefix(front, recorded)
}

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

fn backup(front: &[u8; 2 * SECTOR], blocks: u64) -> bool {
    blocks > (PREFIX + BACKUP) as u64 && front.iter().all(|&byte| byte == 0)
}

// Keep scratch mutations on failure, but never synthesize or change a partition entry.
fn reconstruct(data: &mut Snapshot, blocks: u64) -> bool {
    let (front, tail) = data.split_at_mut(PREFIX * SECTOR);
    let (entries, header) = tail.split_at_mut(ENTRIES);
    let Some(Table {
        start,
        count,
        width,
    }) = table(header)
    else {
        return false;
    };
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
    // The controller copies the verified header into LBA 1 just before submission.
    true
}
