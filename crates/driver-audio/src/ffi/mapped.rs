// SPDX-License-Identifier: MIT
//! Mapped buffer checks from tests/drivers/hdmi_audio_slot_test.cpp at 7e87ad80.

use super::{AudioFormat, Dma, Output, Ring, StreamFormat, transport};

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
    let unity = 1 << 16;
    let mut gain = unity;
    let first = frame as u32;
    // SAFETY: Both buffers cover the selected frame from frame zero. The PCM
    // allocation supports either stride. The checked ring stays exclusive and
    // the disjoint stack gain is initialized for this synchronous call.
    unsafe {
        output.clip(
            mix.as_ptr().cast(),
            pcm.as_mut_ptr().cast(),
            first..first + 1,
            &AudioFormat::new(stream),
            &mut gain,
            unity,
        );
    }
}
