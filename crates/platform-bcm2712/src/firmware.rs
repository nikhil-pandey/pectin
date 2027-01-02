//! Mode register and version replies from the VideoCore property mailbox.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::{Channel, Mailbox};

pub(crate) enum ReadError {
    Unavailable,
    Malformed,
}

// Only publish a manufacturer name for an MR5 ID listed by sysinfo_pi5.cpp.
pub(crate) fn vendor(id: u8) -> Option<&'static CStr> {
    Some(match id {
        0x01 => c"Samsung",
        0x05 => c"Nanya",
        0x06 => c"SK hynix",
        0x08 => c"Winbond",
        0x09 => c"ESMT",
        0xff => c"Micron",
        _ => return None,
    })
}

pub(crate) fn geometry(mr8: u8) -> (u32, u32) {
    let index = usize::from((mr8 >> 2) & 15);
    let density = [4, 6, 8, 12, 16, 24, 32].get(index).copied().unwrap_or(0);
    let width = if mr8 >> 6 == 1 { 8 } else { 16 };
    (density, width)
}

pub(crate) fn register(
    channel: &Channel,
    number: u8,
    reply: &mut [u8; 160],
) -> Result<u8, ReadError> {
    let mut command = *b"readmr 0";
    command[7] = b'0'.wrapping_add(number);
    let Some((0, length)) = channel.command(&command, reply) else {
        return Err(ReadError::Unavailable);
    };
    reply
        .get(..length)
        .and_then(read_mr)
        .ok_or(ReadError::Malformed)
}

pub(crate) fn version(
    channel: &Channel,
    bootloader: bool,
    output: &mut [MaybeUninit<u8>; 128],
) -> bool {
    let (command, lines): (&[u8], u32) = if bootloader {
        (b"bootloader_version", 2)
    } else {
        (b"version", 3)
    };
    let mut reply = [0; 512];
    let Some((0, length)) = channel.command(command, &mut reply) else {
        return false;
    };
    reply
        .get(..length)
        .is_some_and(|text| version_line(text, lines, output))
}

pub(crate) fn config(channel: &Channel, output: &mut [u8; 1024]) -> u32 {
    match channel.command(b"bootloader_config", output) {
        Some((0, length)) => length as u32 + 1, // Include the terminator in OSData.
        _ => 0,
    }
}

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
