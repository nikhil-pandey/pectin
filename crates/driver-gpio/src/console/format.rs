//! Bounded diagnostics from platform/bcm2712/uart_log.hpp at 6be6e51c.
use core::ffi::CStr;

struct Number {
    width: u32,
    zero: bool,
    hexadecimal: bool,
    upper: bool,
}

impl Number {
    fn write(self, mut value: u64, negative: bool, put: &mut impl FnMut(u8)) {
        let base = if self.hexadecimal { 16 } else { 10 };
        let mut digits = [0; 24];
        let mut count = 0;
        for output in &mut digits {
            let digit = (value % base) as u8;
            *output = if digit < 10 {
                b'0' + digit
            } else {
                (if self.upper { b'A' } else { b'a' }) + (digit - 10)
            };
            count += 1;
            value /= base;
            if value == 0 {
                break;
            }
        }

        // The old formatter capped only the sign and leading padding.
        let mut written = 0;
        if negative && self.zero {
            put(b'-');
            written += 1;
        }
        let length = count as u32 + u32::from(negative);
        for _ in length..self.width {
            if written >= 22 {
                break;
            }
            put(if self.zero { b'0' } else { b' ' });
            written += 1;
        }
        if negative && !self.zero {
            put(b'-');
        }
        for digit in digits.into_iter().take(count).rev() {
            put(digit);
        }
    }
}

/// # Safety
/// Lend a live NUL-terminated string for each non-null %s argument.
pub(super) unsafe fn line<'a>(buffer: &'a mut [u8; 256], format: &CStr, words: &[u64]) -> &'a [u8] {
    let mut length = 0;
    let mut put = |byte| {
        if length < 255 {
            buffer[length] = byte;
            length += 1;
        }
    };
    let mut bytes = format.to_bytes().iter().copied().peekable();
    let mut arguments = words.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'%' || bytes.next_if_eq(&b'%').is_some() {
            put(byte);
            continue;
        }
        let zero = bytes.next_if_eq(&b'0').is_some();
        let mut width = 0u32;
        while let Some(digit) = bytes.next_if(u8::is_ascii_digit) {
            width = width.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'));
        }
        let mut long = false;
        while bytes.next_if_eq(&b'l').is_some() {
            long = true;
        }
        let Some(kind) = bytes.next() else {
            break;
        };
        let word = arguments.next().unwrap_or(0);
        let number = Number {
            width,
            zero,
            hexadecimal: matches!(kind, b'x' | b'X' | b'p'),
            upper: kind == b'X',
        };
        match kind {
            b'd' | b'i' => {
                let value = if long {
                    word as i64
                } else {
                    i64::from(word as i32)
                };
                number.write(value.unsigned_abs(), value < 0, &mut put);
            }
            b'u' | b'x' | b'X' => {
                let value = if long { word } else { u64::from(word as u32) };
                number.write(value, false, &mut put);
            }
            b'p' => {
                put(b'0');
                put(b'x');
                Number { width: 0, ..number }.write(word, false, &mut put);
            }
            b'c' => put(word as u8),
            b's' => {
                let string = if word == 0 {
                    c"(null)"
                } else {
                    // SAFETY: The word is a string pointer lent by the caller.
                    unsafe { CStr::from_ptr(word as *const _) }
                };
                for &byte in string.to_bytes() {
                    put(byte);
                }
            }
            _ => {
                put(b'%');
                put(kind);
            }
        }
    }
    // The caller starts with a zeroed buffer. The last byte stays clear.
    buffer.get(..length).unwrap_or_default()
}
