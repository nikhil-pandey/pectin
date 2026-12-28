//! Mode register and version replies from the VideoCore property mailbox.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

// The final data field wins, even if an earlier value was valid.
fn parse_readmr(reply: &[u8]) -> Option<u16> {
    const FIELD: &[u8] = b"data:";
    let last = reply.windows(FIELD.len()).rposition(|word| word == FIELD)?;
    let mut data = reply.get(last + FIELD.len()..)?;
    while let [b' ', rest @ ..] = data {
        data = rest;
    }
    let (base, digits) = match data {
        [b'0', b'x' | b'X', rest @ ..] => (16, rest),
        _ => (10, data),
    };
    let mut value = None;
    for &byte in digits {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' if base == 16 => byte - b'a' + 10,
            b'A'..=b'F' if base == 16 => byte - b'A' + 10,
            _ => break,
        };
        let next = u32::from(value.unwrap_or(0u16)) * base + u32::from(digit);
        value = Some(u16::try_from(next).ok()?);
    }
    value
}

// The firmware parser accepts 16 bits, but each LPDDR mode register holds one byte.
pub(crate) fn read_mr(reply: &[u8]) -> Option<u8> {
    u8::try_from(parse_readmr(reply)?).ok()
}

pub(crate) fn version_line(reply: &[u8], lines: u32, out: &mut [MaybeUninit<u8>]) -> bool {
    if reply.is_empty() || reply.starts_with(b"error=") {
        return false;
    }
    let limit = if lines == 0 {
        usize::MAX
    } else {
        lines as usize
    };
    let mut remaining = out.iter_mut();
    let mut written = false;
    let mut space = false;
    // Count the original lines before dropping copyright notices.
    for line in reply.split(|&byte| byte == b'\n').take(limit) {
        if line.starts_with(b"Copyright") {
            continue;
        }
        for &byte in line {
            if remaining.len() <= 1 {
                break;
            }
            if matches!(byte, b' ' | b'\t' | b'\r') {
                space = written;
                continue;
            }
            // With just one character left, keep the text and omit its separator.
            if space
                && remaining.len() > 2
                && let Some(slot) = remaining.next()
            {
                slot.write(b' ');
            }
            if let Some(slot) = remaining.next() {
                slot.write(byte);
                written = true;
            }
            space = false;
        }
        space = written;
    }
    if let Some(terminator) = remaining.next() {
        terminator.write(0);
    }
    written
}
