//! WindowServer shader library selection and AIR lookup from graphics/metal/device.m at 63f7599.
#![forbid(unsafe_code)]

use core::ffi::CStr;

pub(crate) const QUARTZ_CORE: i32 = 1;
pub(crate) const SKY_LIGHT: i32 = 2;
const HEADER: usize = 0x58;

fn word<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    bytes.get(offset..)?.first_chunk().copied()
}

fn little_size(bytes: &[u8], offset: usize) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(word(bytes, offset)?)).ok()
}

// The first MTLB slice in file order wins regardless of its CPU type.
pub(crate) fn archive(file: &[u8]) -> Option<&[u8]> {
    if file.len() <= HEADER {
        return None;
    }
    if file.starts_with(b"MTLB") {
        return Some(file);
    }
    if u32::from_be_bytes(word(file, 0)?) != 0xcafe_babe {
        return None;
    }
    let count = u32::from_be_bytes(word(file, 4)?) as usize;
    let (entries, _) = file[8..].as_chunks::<20>();
    for entry in entries.iter().take(count) {
        let offset = u32::from_be_bytes(word(entry, 8)?) as usize;
        let length = u32::from_be_bytes(word(entry, 12)?) as usize;
        if length > HEADER
            && let Some(slice) = file.get(offset..).and_then(|s| s.get(..length))
            && slice.starts_with(b"MTLB")
        {
            return Some(slice);
        }
    }
    None
}

fn function<'a>(archive: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let list = archive.get(little_size(archive, 0x18)?..)?;
    let bitcode = archive
        .get(little_size(archive, 0x48)?..)?
        .get(..little_size(archive, 0x50)?)?;
    let count = u32::from_le_bytes(word(list, 0)?);
    let mut entries = list.get(4..)?;
    for _ in 0..count {
        let length = u32::from_le_bytes(word(entries, 0)?) as usize;
        let (entry, rest) = entries.split_at_checked(length)?;
        entries = rest;
        let mut tags = entry.get(4..)?;
        let mut matches = false;
        let mut size = 0;
        let mut offset = None;
        while tags.len() >= 6 && !tags.starts_with(b"ENDT") {
            let length = u16::from_le_bytes(word(tags, 4)?) as usize;
            // A truncated final tag ends this entry without discarding
            // any complete tags that have already matched.
            let Some((payload, rest)) = tags[6..].split_at_checked(length) else {
                break;
            };
            match &tags[..4] {
                b"NAME" => {
                    matches = payload.starts_with(name) && payload.get(name.len()) == Some(&0)
                }
                b"MDSZ" if length >= 8 => size = little_size(payload, 0)?,
                b"OFFT" if length >= 24 => offset = Some(little_size(payload, 16)?),
                _ => {}
            }
            tags = rest;
        }
        // The first matching name decides the result, including a miss
        // when its bitcode range is absent or extends past the section.
        if matches {
            if size == 0 {
                return None;
            }
            return bitcode.get(offset?..)?.get(..size);
        }
    }
    None
}

pub(crate) fn lookup<'a>(
    source: i32,
    name: Option<&[u8]>,
    mut load: impl FnMut(i32) -> Option<&'a [u8]>,
) -> (Option<&'a [u8]>, &'static CStr) {
    // A known library must supply the shader itself. Only untagged
    // functions try both archives, with QuartzCore taking precedence.
    let mut find = |library| function(load(library)?, name?);
    match source {
        QUARTZ_CORE => (find(QUARTZ_CORE), c"QuartzCore"),
        SKY_LIGHT => (find(SKY_LIGHT), c"SkyLight"),
        _ => {
            if let Some(code) = find(QUARTZ_CORE) {
                (Some(code), c"QuartzCore (by name: library origin not seen)")
            } else if let Some(code) = find(SKY_LIGHT) {
                (Some(code), c"SkyLight (by name: library origin not seen)")
            } else {
                (None, c"QuartzCore or SkyLight")
            }
        }
    }
}
