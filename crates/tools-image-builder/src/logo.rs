//! Encode the opaque AppKit framebuffer from tools/graphics/boot_logo.swift at 3b4a9627.
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use std::process::ExitCode;

const WIDTH: u16 = 336;
const HEIGHT: u16 = 224;
const BYTES: usize = WIDTH as usize * HEIGHT as usize * 4;

fn encode() -> io::Result<()> {
    let mut pixels = Vec::with_capacity(BYTES);
    io::stdin()
        .lock()
        .take(BYTES as u64 + 1)
        .read_to_end(&mut pixels)?;
    if pixels.len() != BYTES {
        return Err(io::Error::other("Expected a 336 × 224 BGRA framebuffer"));
    }
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    for [blue, green, red, alpha] in &mut *pixels {
        if *alpha != 255 {
            return Err(io::Error::other("The boot artwork must be opaque"));
        }
        // Only grayscale edges are rounded. Keep the fruit colors exact.
        if *blue == *green && *green == *red {
            let gray = ((u16::from(*blue) + 1) / 3 * 3) as u8;
            *blue = gray;
            *green = gray;
            *red = gray;
        }
    }

    let mut palette = Vec::new();
    let mut runs = Vec::new();
    let mut remaining: &[_] = pixels;
    while let Some(&color) = remaining.first() {
        let index = match palette.iter().position(|&entry| entry == color) {
            Some(index) => index,
            None => {
                if palette.len() == 256 {
                    return Err(io::Error::other("Boot artwork exceeds 256 colors"));
                }
                palette.push(color);
                palette.len() - 1
            }
        };
        // A run may cross a row. Zero is reserved for the terminator.
        let count = remaining
            .iter()
            .take(255)
            .take_while(|&&pixel| pixel == color)
            .count();
        runs.extend_from_slice(&[count as u8, index as u8]);
        remaining = &remaining[count..];
    }
    if palette.len() <= 1 {
        return Err(io::Error::other("The boot artwork is blank"));
    }
    runs.push(0);

    let mut out = io::stdout().lock();
    for word in [WIDTH, HEIGHT, palette.len() as u16, 0] {
        out.write_all(&word.to_le_bytes())?;
    }
    out.write_all(palette.as_flattened())?;
    out.write_all(&runs)?;
    out.flush()
}

fn main() -> ExitCode {
    match encode() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("boot_logo: {error}");
            ExitCode::FAILURE
        }
    }
}
