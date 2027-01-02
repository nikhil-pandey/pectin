// SPDX-License-Identifier: MIT
//! Mapped buffer checks from tests/drivers/hdmi_audio_slot_test.cpp at 7e87ad80.

use super::{AudioFormat, Controls, Dma, Output, Ring, StreamFormat, transport};
use crate::link::diagnostics::{Message, Shape};
use core::ffi::{CStr, c_char, c_int};

// SAFETY: The hosted fixture uses the platform C library's snprintf, as
// in tests/drivers/hdmi_audio_slot_test.cpp at d98e877e.
unsafe extern "C" {
    fn snprintf(out: *mut c_char, size: usize, format: *const c_char, ...) -> c_int;
}

pub(crate) fn render(message: Message<'_>) -> std::string::String {
    let (format, shape, words) = message.parts();
    // Check every conversion before passing a driver format to C varargs.
    // All arguments are unsigned words apart from the final string in Text.
    let mut fields = format.to_bytes().split(|&byte| byte == b'%').skip(1);
    for _ in words {
        let field = fields.next().unwrap();
        assert!(field.starts_with(b"u") || field.starts_with(b"x") || field.starts_with(b"08x"));
    }
    if shape == Shape::Text {
        assert!(fields.next().unwrap().starts_with(b"s"));
    }
    assert!(fields.next().is_none());

    let mut output = [0u8; 512];
    let out = output.as_mut_ptr().cast();
    let size = output.len();
    let fmt = format.as_ptr();
    let byte = |word: u32| u32::from(word as u8);
    // SAFETY: The checked conversions match the arguments below. The
    // strings are static and terminated. The output is writable for size
    // bytes and disjoint from all input strings and words.
    unsafe {
        match (shape, words) {
            (Shape::Plain, []) => snprintf(out, size, c"%s".as_ptr(), fmt),
            (Shape::Word, [a]) => snprintf(out, size, fmt, *a),
            (Shape::Pair, [a, b]) => snprintf(out, size, fmt, *a, *b),
            (Shape::Triple, [a, b, c]) => snprintf(out, size, fmt, *a, *b, *c),
            (Shape::Pcm, [a, b, c]) => snprintf(out, size, fmt, *a, byte(*b), byte(*c)),
            (Shape::Started, [a, b, c, d, e]) => {
                snprintf(out, size, fmt, *a, *b, byte(*c), byte(*d), *e)
            }
            (Shape::Text, [a]) => snprintf(out, size, fmt, *a, message.text().unwrap().as_ptr()),
            (Shape::Stream, [a, b, c, d, e, f]) => snprintf(out, size, fmt, *a, *b, *c, *d, *e, *f),
            (Shape::Channel, [a, b, c, d, e, f, g, h]) => {
                snprintf(out, size, fmt, *a, *b, *c, *d, *e, *f, *g, *h)
            }
            _ => unreachable!(),
        };
    }
    CStr::from_bytes_until_nul(&output)
        .unwrap()
        .to_str()
        .unwrap()
        .into()
}

fn mapping<'a>(ring: &'a mut Ring, words: &'a mut [u32]) -> Output<'a> {
    assert!(matches!(ring.channels(), 2 | 6 | 8));
    assert!(core::mem::size_of_val(words) >= transport::MAX_BYTES + 32);
    Output {
        ring,
        base: words.as_mut_ptr(),
    }
}

pub(crate) fn describe(ring: &mut Ring, words: &mut [u32], dma: Dma) -> bool {
    let output = mapping(ring, words);
    // SAFETY: The exclusive host mapping covers all frames and the descriptor.
    // The channel count cannot change while borrowed. No device reads it.
    unsafe { output.describe(dma) }
}

pub(crate) fn publish(
    ring: &mut Ring,
    words: &mut [u32],
    stream: StreamFormat,
    frame: usize,
    samples: &[i32],
) {
    assert_eq!(ring.channels(), stream.channels);
    assert!(matches!(stream.bits, 16 | 20 | 24));
    assert!(frame < transport::RING_FRAMES as usize);
    let output = mapping(ring, words);
    let channels = usize::from(stream.channels);
    let mut mix = std::vec![0.0f32; (frame + 1) * channels];
    let mut pcm = std::vec![0i32; mix.len()];
    for (channel, &sample) in samples[..channels].iter().enumerate() {
        // Every high-aligned 24-bit input is exact in binary32 at unity.
        mix[frame * channels + channel] = sample as f32 / 8_388_608.0;
    }
    let controls = Controls::new();
    let first = frame as u32;
    // SAFETY: Both buffers cover the selected frame from frame zero. The PCM
    // allocation supports either stride. The checked ring stays exclusive.
    unsafe {
        output.clip(
            mix.as_ptr().cast(),
            pcm.as_mut_ptr().cast(),
            first..first + 1,
            &AudioFormat::new(stream),
            &controls,
        );
    }
}
