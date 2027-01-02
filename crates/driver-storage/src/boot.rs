//! Startup record and publication policy from boot_device.cpp at fa7c578.
#![forbid(unsafe_code)]

use core::ffi::CStr;

// The freestanding memcpy uses XNU's reserved x18. Keep the copies bounded
// and write firmware fields directly to the caller's initialized arrays.
#[inline(never)]
pub(crate) fn copy_field(destination: &mut [u8], source: &[u8]) {
    for (index, &byte) in source.iter().enumerate() {
        if let Some(out) = destination.get_mut(index) {
            *out = byte;
        }
    }
}

pub fn format_uuid(uuid: &[u8; 16], text: &mut [u8; 37]) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut output = text.iter_mut();
    for (index, byte) in uuid.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10)
            && let Some(dash) = output.next()
        {
            *dash = b'-';
        }
        if let (Some(high), Some(low)) = (output.next(), output.next()) {
            *high = HEX[usize::from(byte >> 4)];
            *low = HEX[usize::from(byte & 15)];
        }
    }
    text[36] = 0;
}

#[repr(u8)]
#[derive(PartialEq)]
pub enum Selection {
    Absent,
    Malformed,
    Recorded,
}

/// The last root=PARTUUID= token wins, even when malformed. A property
/// with no such token leaves any prior record untouched.
pub fn bootargs(
    bytes: &[u8],
    canonical: &mut [u8; 16],
    gpt: &mut [u8; 16],
    text: &mut [u8; 37],
    mut parse: impl FnMut(&[u8; 37], &mut [u8; 16]) -> bool,
) -> Selection {
    let mut selection = Selection::Absent;
    let args = bytes.split(|&b| b == 0).next().unwrap_or_default();
    for token in args.split(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')) {
        let Some(value) = token.strip_prefix(b"root=PARTUUID=") else {
            continue;
        };
        selection = Selection::Malformed;
        let Ok(value) = <&[u8; 36]>::try_from(value) else {
            continue;
        };
        let mut input = [0; 37];
        copy_field(&mut input[..36], value);
        let mut uuid = [0; 16];
        if parse(&input, &mut uuid) && uuid != [0; 16] {
            selection = Selection::Recorded;
            copy_field(canonical, &uuid);
        }
    }
    if selection == Selection::Recorded {
        // GPT encodes only the first three fields little-endian.
        copy_field(gpt, canonical);
        gpt[..4].reverse();
        gpt[4..6].reverse();
        gpt[6..8].reverse();
        format_uuid(canonical, text);
    }
    selection
}

/// USB mass storage and NVMe boots defer even an exact clone on the SD slot.
pub fn publish_sd(mode: u32, recorded: bool, has_apfs: bool, holds_root: bool) -> bool {
    if matches!(mode, 4 | 6) {
        return false;
    }
    if recorded { holds_root } else { has_apfs }
}

pub fn mode_name(mode: u32) -> &'static CStr {
    match mode {
        1 => c"SD card",
        2 => c"network",
        3 => c"RPIBOOT",
        4 => c"USB mass storage",
        6 => c"NVMe",
        7 => c"HTTP",
        _ => c"unknown",
    }
}

// IOFindBSDRoot unserializes this property before checking rd= and boot-uuid.
// Preserve either selector already installed under /chosen, in priority order.
pub fn root_matching(
    text: &[u8; 37],
    existing: bool,
    boot_uuid: bool,
    xml: &mut [u8; 256],
) -> Result<u32, &'static CStr> {
    if existing {
        return Err(c"root-matching");
    }
    if boot_uuid {
        return Err(c"boot-uuid");
    }

    const PREFIX: &[u8] = b"<dict><key>IOProviderClass</key><string>IOMedia</string>\
                            <key>IOPropertyMatch</key><dict><key>UUID</key><string>";
    const SUFFIX: &[u8] = b"</string></dict></dict>\0";
    const _: () = assert!(PREFIX.len() + 37 + SUFFIX.len() <= 256);

    let uuid = text.split(|&byte| byte == 0).next().unwrap_or_default();
    copy_field(xml, PREFIX);
    copy_field(&mut xml[PREFIX.len()..], uuid);
    let end = PREFIX.len() + uuid.len();
    copy_field(&mut xml[end..], SUFFIX);
    Ok((end + SUFFIX.len()) as u32)
}
