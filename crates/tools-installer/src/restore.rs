//! Read the IM4P fields used by tools/prepare/restore.py at fadd73b.

use std::ops::Range;

fn field(data: &[u8], offset: usize, tag: u8) -> Result<Range<usize>, &'static str> {
    // The Python reader indexes the two header bytes individually. Check
    // the tag first even if this is the last byte in the member.
    if *data.get(offset).ok_or("index out of range")? != tag {
        return Err("Unexpected IM4P field");
    }
    let length = *data.get(offset + 1).ok_or("index out of range")?;
    let mut start = offset + 2;
    let size = if length < 128 {
        usize::from(length)
    } else {
        let count = usize::from(length & 127);
        if !(1..=4).contains(&count) {
            return Err("Invalid DER length");
        }
        let bytes = data.get(start..start + count).ok_or("Truncated IM4P")?;
        start += count;
        bytes
            .iter()
            .fold(0usize, |n, &byte| (n << 8) | usize::from(byte))
    };
    let end = start.checked_add(size).ok_or("Truncated IM4P")?;
    if end > data.len() {
        return Err("Truncated IM4P");
    }
    Ok(start..end)
}

pub fn payload<'a>(data: &'a [u8], kind: &[u8]) -> Result<&'a [u8], &'static str> {
    let container = field(data, 0, 0x30)?;
    let mut position = container.start;
    // Check each field against the full member. The description is opaque.
    for expected in [b"IM4P".as_slice(), kind, b""] {
        let text = field(data, position, 0x16)?;
        position = text.end;
        if !expected.is_empty() && &data[text] != expected {
            return Err("Wrong IM4P type");
        }
    }
    let content = field(data, position, 4)?;
    if content.end > container.end {
        return Err("Invalid IM4P payload size");
    }
    Ok(&data[content])
}
