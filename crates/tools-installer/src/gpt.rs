//! Protective MBR and both GPT copies from tools/prepare/layout.py.

const SECTOR: u64 = 512;
const MIB: u64 = 1024 * 1024;
const MIN_DRIVE: u64 = 31_000_000_000; // Matches Drive.minimumBytes(intelApps: false).
const SIZE_ERROR: &str = "A drive of at least 32 GB with 512-byte logical sectors is required";
const TABLE_SECTORS: u64 = 128 * 128 / SECTOR;

// IEEE CRC32, as used for the GPT reader in kernel-keystore/src/crc32.rs.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

pub fn partition_map(size: &str, ids: &[u8]) -> Result<Vec<u8>, &'static str> {
    let size: u64 = size.parse().map_err(|_| SIZE_ERROR)?;
    if size < MIN_DRIVE || !size.is_multiple_of(SECTOR) {
        return Err(SIZE_ERROR);
    }
    // Four (type, unique) GUID pairs in GPT byte order, then the disk GUID.
    let (partitions, disk) = ids.as_chunks::<32>();
    if partitions.len() != 4 || disk.len() != 16 {
        return Err("Expected four GPT identities and a disk GUID");
    }
    let last = size / SECTOR - 1;
    // Exclude the backup table and header before aligning the iBoot container.
    let isc_end = (size - (TABLE_SECTORS + 1) * SECTOR) / MIB * MIB;
    let isc_start = isc_end - 2048 * MIB;
    let boot_end = 2 * MIB + 1024 * MIB;
    let ranges = [
        ("Pectin Store", MIB, 2 * MIB),
        ("BOOT", 2 * MIB, boot_end),
        ("Pectin System", boot_end, isc_start),
        ("iBootSystemContainer", isc_start, isc_end),
    ];
    let mut table = [[0; 128]; 128];
    for (index, (name, start, stop)) in ranges.into_iter().enumerate() {
        let entry = &mut table[index];
        entry[..32].copy_from_slice(&partitions[index]);
        entry[32..40].copy_from_slice(&(start / SECTOR).to_le_bytes());
        entry[40..48].copy_from_slice(&(stop / SECTOR - 1).to_le_bytes());
        for (unit, bytes) in name.encode_utf16().zip(entry[56..].as_chunks_mut::<2>().0) {
            bytes.copy_from_slice(&unit.to_le_bytes());
        }
    }

    let table = table.as_flattened();
    let table_crc = crc32(table);
    let header = |here: u64, other: u64, entries: u64| {
        let mut data = [0; SECTOR as usize];
        data[..8].copy_from_slice(b"EFI PART");
        data[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
        data[12..16].copy_from_slice(&92u32.to_le_bytes());
        let bounds = [here, other, TABLE_SECTORS + 2, last - TABLE_SECTORS - 1];
        data[24..56].copy_from_slice(bounds.map(u64::to_le_bytes).as_flattened());
        data[56..72].copy_from_slice(disk);
        data[72..80].copy_from_slice(&entries.to_le_bytes());
        data[80..84].copy_from_slice(&128u32.to_le_bytes());
        data[84..88].copy_from_slice(&128u32.to_le_bytes());
        data[88..92].copy_from_slice(&table_crc.to_le_bytes());
        let checksum = crc32(&data[..92]);
        data[16..20].copy_from_slice(&checksum.to_le_bytes());
        data
    };

    let mut output = vec![0; SECTOR as usize];
    output[446..454].copy_from_slice(&[0, 0, 2, 0, 0xee, 0xff, 0xff, 0xff]);
    output[454..458].copy_from_slice(&1u32.to_le_bytes());
    let count = u32::try_from(last).unwrap_or(u32::MAX);
    output[458..462].copy_from_slice(&count.to_le_bytes());
    output[510..].copy_from_slice(&[0x55, 0xaa]);
    output.extend_from_slice(&header(1, last, 2));
    output.extend_from_slice(table);
    output.extend_from_slice(table);
    output.extend_from_slice(&header(last, 1, last - TABLE_SECTORS));
    Ok(output)
}
