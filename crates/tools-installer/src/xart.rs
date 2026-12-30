//! Detached iBoot volume checkpoints from tools/prepare/apfs.py at 69818616.
//! Apple File System Reference, obj_phys_t and apfs_superblock_t.

const BLOCK_SIZE: usize = 4096;
const XART_ROLE: [u8; 2] = (4u16 << 6).to_le_bytes();
const INVALID: &str = "Unexpected xART volume superblock";

fn checksum(block: &[u8; BLOCK_SIZE]) -> [u8; 8] {
    // Skip the stored checksum. With 1022 little-endian words both sums
    // fit in u64 before the final Fletcher reductions.
    let mut total = 0u64;
    let mut weighted = 0u64;
    for &word in block[8..].as_chunks::<4>().0 {
        total += u64::from(u32::from_le_bytes(word));
        weighted += total;
    }
    let modulus = u64::from(u32::MAX);
    let low = modulus - (total + weighted) % modulus;
    let high = modulus - (total + low) % modulus;
    (low | high << 32).to_le_bytes()
}

/// Return only the checksum and role fields in input order. The parent
/// retains the image offsets and applies nothing until the batch succeeds.
pub fn updates(request: &mut [u8]) -> Result<Vec<u8>, &'static str> {
    let (identity, data) = request.split_at_mut_checked(16).ok_or(INVALID)?;
    let (blocks, []) = data.as_chunks_mut::<BLOCK_SIZE>() else {
        return Err(INVALID);
    };
    if blocks.is_empty() {
        return Err("Missing xART superblock");
    }
    let mut output = Vec::with_capacity(10 * blocks.len());
    for block in blocks {
        if &block[32..36] != b"APSB"
            || block[0xf0..0x100] != *identity
            || block[..8] != checksum(block)
            || &block[0x2c0..0x2c5] != b"xART\0"
            || block[0x3c4..0x3c6] != [0, 0]
        {
            return Err(INVALID);
        }
        block[0x3c4..0x3c6].copy_from_slice(&XART_ROLE);
        output.extend_from_slice(&checksum(block));
        output.extend_from_slice(&XART_ROLE);
    }
    Ok(output)
}
