//! Property lookup from drivers/wifi/wifi_board_fdt.hpp at 967b21c,
//! moved from the driver-wifi Rust port at 78de17a.
#![forbid(unsafe_code)]

/// Maximum length of the firmware copy, in bytes.
pub const FDT_MAX: usize = 0x10_0000;
pub(crate) const FDT_SIZE: core::ops::RangeInclusive<usize> = 40..=FDT_MAX;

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

/// Find the first matching property in the copied tree. Paths and keys omit
/// their NUL terminator. The root path is empty. An empty value is a present
/// flag and remains distinct from a missing property or malformed input.
pub fn property<'a>(tree: &'a [u8], path: &[u8], key: &[u8]) -> Option<&'a [u8]> {
    if !FDT_SIZE.contains(&tree.len())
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
