//! The SD media cases in tests/drivers/partition_host_test.cpp at 3248f95e.

use super::card::{self, Card, Repair, Transfer};
use super::prefix;

// Keep the fixture's GPT checksums independent of the driver's nibble table.
// Advance the same reflected CRC-32 one bit at a time.
fn fixture_checksum(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let polynomial = if crc & 1 != 0 { 0xedb8_8320 } else { 0 };
            crc = (crc >> 1) ^ polynomial;
        }
    }
    !crc
}

fn header(header: &mut [u8], location: u64, other: u64, table: u64) {
    header[..8].copy_from_slice(b"EFI PART");
    header[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
    header[12..16].copy_from_slice(&92u32.to_le_bytes());
    header[24..32].copy_from_slice(&location.to_le_bytes());
    header[32..40].copy_from_slice(&other.to_le_bytes());
    header[40..48].copy_from_slice(&34u64.to_le_bytes());
    header[48..56].copy_from_slice(&94u64.to_le_bytes());
    header[72..80].copy_from_slice(&table.to_le_bytes());
    header[80..84].copy_from_slice(&128u32.to_le_bytes());
    header[84..88].copy_from_slice(&128u32.to_le_bytes());
}

fn partition(entry: &mut [u8]) {
    entry[..16].copy_from_slice(&0xef57347c_0000_aa11_aa11_00306543ecac_u128.to_be_bytes());
    entry[16] = 7;
    entry[32..40].copy_from_slice(&40u64.to_le_bytes());
    entry[40..48].copy_from_slice(&54u64.to_le_bytes());
}

#[test]
fn snapshot() {
    let mut storage = [0; 34 * 512 + 1];
    let disk = &mut storage[1..];
    header(&mut disk[512..1024], 1, 127, 2);
    disk[512 + 84..512 + 88].copy_from_slice(&136u32.to_le_bytes());
    let offset = 1024 + 3 * 136;
    partition(&mut disk[offset..]);
    let mut uuid = [0; 16];
    uuid[0] = 7;
    let recorded = Some(&uuid);
    assert!(!prefix(&disk[..3 * 512], recorded).has_apfs);
    assert!(prefix(&disk[..4 * 512], recorded).has_root);
    disk[offset + 40..offset + 48].copy_from_slice(&39u64.to_le_bytes());
    assert!(!prefix(&disk[..4 * 512], recorded).has_root);
    disk[512 + 72..512 + 80].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(!prefix(disk, recorded).has_apfs);
}

#[test]
fn partition_checksum() {
    assert_eq!(fixture_checksum(b"123456789"), 0xcbf4_3926);
    assert_eq!(card::checksum(b"123456789"), 0xcbf4_3926);
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Primary,
    Entries,
    Backup,
    Header,
    Geometry,
    Read,
    Write,
    Readback,
}

struct Medium {
    disk: [u8; 128 * 512],
    work: [u8; 64 * 1024],
    initialized: usize,
    requested: bool,
    fault: Fault,
    reads: u32,
    writes: u32,
}

impl Card for Medium {
    fn transfer(&mut self, request: Transfer) -> bool {
        assert!(request.fits(self.work.len() / 512, self.initialized));
        let Transfer {
            lba,
            offset,
            count,
            read,
        } = request;
        assert!(lba + count as u64 <= 128 && offset * 512 + count * 512 <= self.work.len());
        let start = lba as usize * 512;
        let data = &mut self.disk[start..start + 512 * count];
        if read {
            self.reads += 1;
            if (self.fault == Fault::Read && self.reads == 2)
                || (self.fault == Fault::Readback && self.reads == 3)
            {
                self.initialized = offset;
                return false;
            }
            self.work[offset * 512..(offset + count) * 512].copy_from_slice(data);
            self.initialized = offset + count;
        } else {
            assert!(self.requested && lba == 0 && count == 2 && self.reads == 2);
            // Mirror the native adapter's copy from the last scratch sector.
            self.work.copy_within(66 * 512..67 * 512, 512);
            self.writes += 1;
            if self.fault == Fault::Write {
                return false;
            }
            data.copy_from_slice(&self.work[offset * 512..(offset + count) * 512]);
        }
        true
    }

    fn bytes(&mut self) -> &mut [u8] {
        &mut self.work[..self.initialized * 512]
    }
}

fn repair_case(fault: Fault, requested: bool) {
    let mut medium = Medium {
        disk: [0; 128 * 512],
        work: [0; 64 * 1024],
        initialized: 0,
        requested,
        fault,
        reads: 0,
        writes: 0,
    };
    let disk = &mut medium.disk;
    let entries = &mut disk[95 * 512..127 * 512];
    partition(entries);
    let checksum = fixture_checksum(entries);
    disk.copy_within(95 * 512..127 * 512, 1024);
    let backup = &mut disk[127 * 512..];
    header(backup, 127, 1, 95);
    if fault == Fault::Geometry {
        backup[48..56].copy_from_slice(&95u64.to_le_bytes());
    }
    backup[88..92].copy_from_slice(&checksum.to_le_bytes());
    let crc = fixture_checksum(&backup[..92]);
    backup[16..20].copy_from_slice(&crc.to_le_bytes());
    match fault {
        Fault::Header => backup[16] = backup[16].wrapping_add(1),
        Fault::Entries => disk[1024] += 1,
        Fault::Primary => disk[300] = 9,
        Fault::Backup => disk[95 * 512 + 16] += 1,
        _ => {}
    }
    let original = medium.disk;
    let mut uuid = [0; 16];
    uuid[0] = 7;
    let mut outcome = Repair::None;
    let found = card::inspect(&mut medium, 128, requested, &mut outcome, Some(&uuid));
    if !requested || !matches!(fault, Fault::None | Fault::Readback) {
        assert!(!found.has_apfs && (medium.writes == 0) == (fault != Fault::Write));
        if !requested {
            assert!(matches!(outcome, Repair::None));
            assert_eq!(medium.reads, 1);
        } else if fault == Fault::Write {
            assert!(matches!(outcome, Repair::Failed));
        } else {
            assert!(matches!(outcome, Repair::Refused));
        }
        assert_eq!(original, medium.disk);
        return;
    }
    assert!(medium.reads == 3 && medium.writes == 1 && matches!(outcome, Repair::Written));
    assert_eq!(found.has_root, fault != Fault::Readback);
    assert_eq!(original[1024..], medium.disk[1024..]);
    assert!(medium.disk[450] == 0xee && medium.disk[510] == 0x55 && medium.disk[511] == 0xaa);
    assert_eq!(medium.disk[458..462], 127u32.to_le_bytes());
    let found = card::inspect(&mut medium, 128, requested, &mut outcome, Some(&uuid));
    assert!(
        found.has_root
            && medium.writes == 1
            && medium.reads == 4
            && matches!(outcome, Repair::Refused)
    );
    let primary = &mut medium.disk[512..1024];
    assert_eq!(primary[24..32], 1u64.to_le_bytes());
    assert_eq!(primary[32..40], 127u64.to_le_bytes());
    assert_eq!(primary[72..80], 2u64.to_le_bytes());
    let crc = u32::from_le_bytes(primary[16..20].try_into().unwrap());
    primary[16..20].fill(0);
    assert_eq!(fixture_checksum(&primary[..92]), crc);
    assert_eq!(card::checksum(&primary[..92]), crc);
}

#[test]
fn repair() {
    repair_case(Fault::None, false);
    for fault in [
        Fault::None,
        Fault::Primary,
        Fault::Entries,
        Fault::Backup,
        Fault::Header,
        Fault::Geometry,
        Fault::Read,
        Fault::Write,
        Fault::Readback,
    ] {
        repair_case(fault, true);
    }
}
