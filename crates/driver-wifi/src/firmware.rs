//! The boot descriptor, copied firmware tree and the single-board NVRAM format.
use core::mem::MaybeUninit;

#[repr(C)]
pub struct Descriptor {
    pub bytes: u32,
    pub binary_bytes: u32,
    pub nvram_bytes: u32,
    pub clm_bytes: u32,
    pub crc32: u32,
}

// Keep the five fields in the caller. Copying the return value out of a
// separate stack slot pulls in compiler-builtins memcpy, which uses XNU's x18.
#[inline(always)]
pub fn descriptor(data: &[u8; 32], address: u32, capacity: u32) -> Option<Descriptor> {
    let [pa, high, bytes, reserved, binary, nvram, clm, crc32] = data
        .as_chunks::<4>()
        .0
        .first_chunk::<8>()?
        .map(u32::from_le_bytes);
    if pa != address
        || high != 0
        || reserved != 0
        || binary == 0
        || nvram == 0
        || clm == 0
        || binary.checked_add(nvram)?.checked_add(clm)? != bytes
        || bytes > capacity
    {
        return None;
    }
    Some(Descriptor {
        bytes,
        binary_bytes: binary,
        nvram_bytes: nvram,
        clm_bytes: clm,
        crc32,
    })
}

fn be32(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_be_bytes(*bytes.get(offset..)?.first_chunk()?) as usize)
}

fn section(bytes: &[u8], start: usize, size: usize) -> Option<&[u8]> {
    bytes.get(be32(bytes, start)?..)?.get(..be32(bytes, size)?)
}

fn match_node(path: &[u8], prefix: usize, name: &[u8]) -> Option<usize> {
    let remaining = path.get(prefix..)?.strip_prefix(b"/")?.strip_prefix(name)?;
    if !remaining.is_empty() && !remaining.starts_with(b"/") {
        return None;
    }
    Some(path.len() - remaining.len())
}

pub const FDT_MAX: usize = 0x10_0000;

pub fn property<'a>(tree: &'a [u8], path: &[u8], key: &[u8]) -> Option<&'a [u8]> {
    if !(40..=FDT_MAX).contains(&tree.len())
        || be32(tree, 0)? != 0xd00d_feed
        || be32(tree, 4)? != tree.len()
        || be32(tree, 20)? < 17
    {
        return None;
    }
    let start = be32(tree, 8)?;
    if start < 40 || start & 3 != 0 {
        return None;
    }
    let mut structure = section(tree, 8, 36)?;
    let strings = section(tree, 12, 32)?;
    const NO_MATCH: usize = 0xffff;
    let mut matched = [0; 32];
    let mut depth = 0usize;
    loop {
        let token = be32(structure, 0)?;
        structure = structure.get(4..)?;
        match token {
            1 => {
                let length = structure.iter().position(|&b| b == 0)?;
                let name = structure.get(..length)?;
                let prefix = if depth == 0 {
                    if length != 0 {
                        return None;
                    }
                    0
                } else {
                    let parent = *matched.get(depth - 1)?;
                    if parent == NO_MATCH {
                        NO_MATCH
                    } else {
                        match_node(path, parent, name).unwrap_or(NO_MATCH)
                    }
                };
                *matched.get_mut(depth)? = prefix;
                depth += 1;
                structure = structure.get((length + 4) & !3..)?;
            }
            2 => depth = depth.checked_sub(1)?,
            3 => {
                let length = be32(structure, 0)?;
                let offset = be32(structure, 4)?;
                structure = structure.get(8..)?;
                let value = structure.get(..length)?;
                if offset >= strings.len() {
                    return None;
                }
                let prefix = *matched.get(depth.checked_sub(1)?)?;
                if prefix != NO_MATCH
                    && prefix == path.len()
                    && strings
                        .get(offset..)?
                        .strip_prefix(key)
                        .is_some_and(|s| s.first() == Some(&0))
                {
                    return Some(value);
                }
                structure = structure.get((length + 3) & !3..)?;
            }
            4 => {} // FDT_NOP
            _ => return None,
        }
    }
}

fn valid_mac(mac: &[u8; 6]) -> bool {
    mac[0] & 1 == 0 && *mac != [0; 6]
}

pub fn board_mac(tree: &[u8]) -> Option<[u8; 6]> {
    let alias = property(tree, b"/aliases", b"wifi0")?;
    let path = alias.strip_suffix(&[0])?;
    if alias.len() > 256 || !path.starts_with(b"/") || path.contains(&0) {
        return None;
    }
    let mac: [u8; 6] = property(tree, path, b"local-mac-address")?
        .try_into()
        .ok()?;
    valid_mac(&mac).then_some(mac)
}

pub const NVRAM_MAX: usize = 4096;

/// Keep calibration entries in order, including repeated keys. Only macaddr is replaced.
pub fn nvram(out: &mut [MaybeUninit<u8>], input: &[u8], mac: &[u8; 6]) -> Option<u32> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if !(8..=NVRAM_MAX).contains(&out.len()) || input.len() > NVRAM_MAX || !valid_mac(mac) {
        return None;
    }
    let mut used = 0;
    let mut replaced = false;
    for line in input.split(|&b| b == b'\n' || b == b'\r') {
        let mut entry = line.split(|&b| b == b'#').next()?;
        while matches!(entry.first(), Some(b' ' | b'\t')) {
            entry = entry.get(1..)?;
        }
        if entry.is_empty() {
            continue;
        }
        if !entry.iter().all(|b| (b' '..=b'~').contains(b)) {
            return None;
        }
        let key = entry.get(..entry.iter().position(|&b| b == b'=')?)?;
        if key.is_empty() || key.contains(&b' ') {
            return None;
        }
        if key == b"macaddr" {
            if replaced {
                return None;
            }
            let target = out.get_mut(used..)?.first_chunk_mut::<26>()?;
            target[..8].write_copy_of_slice(b"macaddr=");
            for (part, &byte) in target[8..].as_chunks_mut::<3>().0.iter_mut().zip(mac) {
                part[0].write(HEX[usize::from(byte >> 4)]);
                part[1].write(HEX[usize::from(byte & 15)]);
                part[2].write(b':');
            }
            target[25].write(0);
            used += 26;
            replaced = true;
        } else {
            let target = out.get_mut(used..)?.get_mut(..entry.len() + 1)?;
            for (dest, &byte) in target.iter_mut().zip(entry) {
                dest.write(byte);
            }
            target.last_mut()?.write(0);
            used += entry.len() + 1;
        }
    }
    let aligned = (used + 4) & !3; // NUL end marker and padding.
    if !replaced || aligned + 4 > out.len() {
        return None;
    }
    out.get_mut(used..aligned)?.fill(MaybeUninit::new(0));
    let words = (aligned / 4) as u32;
    let token = ((!words << 16) | words).to_le_bytes();
    out.get_mut(aligned..)?
        .first_chunk_mut::<4>()?
        .write_copy_of_slice(&token);
    Some((aligned + 4) as u32)
}
