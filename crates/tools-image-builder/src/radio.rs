//! Radio firmware handoff from kernel/pack.py at 21108cf.

use std::error::Error;

// Python str.split() and Unicode regex whitespace include these four
// information separators in addition to the Unicode White_Space property.
fn whitespace(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

// Manual builds consume the original C++ header. The packer checks these
// bytes against the same length and digest as the installer's raw HCD.
fn hcd_header(source: &str) -> Vec<u8> {
    const ARRAY: &str = "kBcm4345C0Hcd[63806]";
    for (position, _) in source.match_indices(ARRAY) {
        let rest = source[position + ARRAY.len()..].trim_start_matches(whitespace);
        let Some((body, suffix)) = rest.strip_prefix("= {").and_then(|s| s.split_once('}')) else {
            continue;
        };
        if body.is_empty() || !suffix.starts_with(';') {
            continue;
        }
        // Only lowercase 0xNNu byte literals match the original reader.
        return body
            .as_bytes()
            .windows(5)
            .filter_map(|bytes| {
                let [b'0', b'x', high, low, b'u'] = *bytes else {
                    return None;
                };
                Some((hex_digit(high)? << 4) | hex_digit(low)?)
            })
            .collect();
    }
    Vec::new()
}

fn options(arguments: &str, directory: bool) -> Result<Vec<u8>, &'static str> {
    let mut wifi = false;
    let mut firmware = false;
    let mut scan = false;
    let mut irq = false;
    let mut hevc_irq = true;
    for argument in arguments.split(whitespace) {
        match argument {
            "pi5_wifi=1" => wifi = true,
            "pi5_wifi_fw=1" => firmware = true,
            "pi5_wifi_scan=1" => scan = true,
            "pi5_wifi_irq=1" => irq = true,
            "pi5_hevc_irq=0" => hevc_irq = false,
            _ => {}
        }
    }
    if irq && !scan {
        return Err("pi5_wifi_irq=1 requires pi5_wifi_scan=1");
    }
    if scan && !firmware {
        return Err("pi5_wifi_scan=1 requires pi5_wifi_fw=1");
    }
    if firmware && (!directory || !wifi) {
        return Err("pi5_wifi_fw=1 requires pi5_wifi=1 and --wifi-firmware-dir");
    }
    Ok(vec![
        firmware as u8,
        hevc_irq as u8,
        (irq || firmware) as u8,
    ])
}

// IEEE CRC32, using the byte update from tools-installer/src/gpt.rs.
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

fn descriptor(
    address: u64,
    payload: &[u8],
    lengths: Option<[u32; 3]>,
) -> Result<Vec<u8>, &'static str> {
    let size = payload.len() as u64;
    let mut record = Vec::new();
    record.extend_from_slice(&address.to_le_bytes());
    record.extend_from_slice(&size.to_le_bytes());
    if let Some(parts) = lengths {
        if parts.map(u64::from).iter().sum::<u64>() != size {
            return Err("Incorrect Wi-Fi firmware sizes");
        }
        for length in parts {
            record.extend_from_slice(&length.to_le_bytes());
        }
    }
    record.extend_from_slice(&crc32(payload).to_le_bytes());
    if lengths.is_none() {
        record.extend_from_slice(&0u32.to_le_bytes());
    }
    Ok(record)
}

pub fn build(fields: &[String], input: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    match fields {
        [operation] if operation == "header" => Ok(hcd_header(str::from_utf8(input)?)),
        [operation, directory] if operation == "options" => {
            Ok(options(str::from_utf8(input)?, directory.parse()?)?)
        }
        [operation, address] if operation == "bluetooth" => {
            Ok(descriptor(address.parse()?, input, None)?)
        }
        [operation, address, binary, nvram, clm] if operation == "wifi" => {
            let lengths = [binary.parse()?, nvram.parse()?, clm.parse()?];
            Ok(descriptor(address.parse()?, input, Some(lengths))?)
        }
        _ => Err("Expected radio header, options, bluetooth or wifi".into()),
    }
}
