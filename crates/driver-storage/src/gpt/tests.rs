//! The unaligned SD snapshot in tests/drivers/partition_host_test.cpp.
use super::prefix;

#[test]
fn snapshot() {
    let mut storage = [0; 34 * 512 + 1];
    let disk = &mut storage[1..];
    let header = &mut disk[512..1024];
    header[..8].copy_from_slice(b"EFI PART");
    header[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
    header[12..16].copy_from_slice(&92u32.to_le_bytes());
    header[24..32].copy_from_slice(&1u64.to_le_bytes());
    header[32..40].copy_from_slice(&127u64.to_le_bytes());
    header[40..48].copy_from_slice(&34u64.to_le_bytes());
    header[48..56].copy_from_slice(&94u64.to_le_bytes());
    header[72..80].copy_from_slice(&2u64.to_le_bytes());
    header[80..84].copy_from_slice(&128u32.to_le_bytes());
    header[84..88].copy_from_slice(&136u32.to_le_bytes());

    let offset = 1024 + 3 * 136;
    let entry = &mut disk[offset..];
    entry[..16].copy_from_slice(&0xef57347c_0000_aa11_aa11_00306543ecac_u128.to_be_bytes());
    entry[16] = 7;
    entry[32..40].copy_from_slice(&40u64.to_le_bytes());
    entry[40..48].copy_from_slice(&54u64.to_le_bytes());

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
    assert_eq!(super::card::checksum(b"123456789"), 0xcbf4_3926);
}
