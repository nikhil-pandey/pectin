//! Hosted Darwin diagnostics shared with the simulated kernel log.

#![allow(unsafe_code, reason = "Darwin diagnostic string pointers")]
use core::ffi::{CStr, c_char};
use core::fmt::Write;
use std::string::String;

// The service uses strings, unsigned and signed integers, and padded hex.
/// # Safety
/// All %s arguments must address live NUL-terminated strings.
pub unsafe fn log_words(format: &CStr, arguments: &[u64]) {
    let mut output = String::new();
    let mut args = arguments.iter().copied();
    let mut bytes = format.to_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            output.push(char::from(byte));
            continue;
        }
        let mut width = 0;
        let value = args.next().unwrap_or(0);
        for spec in bytes.by_ref() {
            match spec {
                b'0'..=b'9' => {
                    width = width * 10 + usize::from(spec - b'0');
                    continue;
                }
                b'l' => continue,
                b's' => {
                    // SAFETY: The producer supplies a string for each %s.
                    let text = unsafe { CStr::from_ptr(value as *const c_char) };
                    output.push_str(&text.to_string_lossy());
                }
                b'x' => write!(output, "{value:0width$x}").unwrap(),
                b'u' => write!(output, "{value:0width$}").unwrap(),
                b'd' => write!(output, "{:0width$}", value as i64).unwrap(),
                other => output.push(char::from(other)),
            }
            break;
        }
    }
    std::print!("{output}");
}
