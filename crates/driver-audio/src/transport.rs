// SPDX-License-Identifier: MIT
//! IEC subframes and DMA4 from drivers/audio/{hdmi_audio_format,audio_transport,iec_tags}.hpp
//! and the cursor and watchdog in hdmi_audio_bcm2712.cpp and hdmi_audio_iokit.cpp.
//! See Project Malum (https://github.com/Cam396/ProjectMalum/commit/bf11e5c)
//! and Linux (https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c).
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

const BLOCK_FRAMES: u32 = 192;
pub const RING_FRAMES: u32 = 64 * BLOCK_FRAMES;

pub const MAX_BYTES: usize = RING_FRAMES as usize * 8 * size_of::<u32>();
const _: () = assert!(MAX_BYTES == 393_216 && RING_FRAMES.is_multiple_of(192));

struct Subframe {
    slot: u32,
    word: u32,
}

pub fn word_length(bits: u32) -> u8 {
    match bits {
        24 => 0x0b,
        20 => 0x0a,
        _ => 0x02,
    }
}

fn subframe(sample: i32, frame: u32, channel: u32, rate: u8, length: u8) -> Subframe {
    // macOS puts center before LFE. HDMI reverses them.
    let slot = match channel {
        2 | 3 => channel ^ 1,
        _ => channel,
    };
    let index = frame % BLOCK_FRAMES;
    let preamble = match (slot, index) {
        (0, 0) => 8, // B
        (0, _) => 2, // M
        _ => 4,      // W
    };
    let status = match index / 8 {
        0 => 4,
        3 => rate,
        4 => length,
        _ => 0,
    };
    let c = u32::from((status >> (index % 8)) & 1);
    let bits = ((sample as u32 & 0xff_ffff) << 4) | (c << 30);
    let mut parity = bits ^ (bits >> 16);
    parity ^= parity >> 8;
    parity ^= parity >> 4;
    parity ^= parity >> 2;
    parity ^= parity >> 1;
    Subframe {
        slot,
        word: bits | ((parity & 1) << 31) | preamble,
    }
}

fn dma_block(
    samples: u64,
    block: u64,
    fifo: u64,
    request: u32,
    bytes: u32,
    interrupt: bool,
) -> Option<[u32; 8]> {
    // The Pi 5 allocation limit is narrower than the DMA4 address
    // fields. The cursor must stay within one 4 GiB window, including its end.
    const LIMIT: u64 = 1 << 36;
    const FIFO_LIMIT: u64 = 1 << 40;
    let bytes = u64::from(bytes);
    if !(1..=31).contains(&request)
        || !(1..=0x3fff_ffff).contains(&bytes)
        || !bytes.is_multiple_of(16)
    {
        return None;
    }
    if samples == 0
        || !samples.is_multiple_of(16)
        || samples > LIMIT - bytes
        || samples >> 32 != (samples + bytes) >> 32
        || block == 0
        || !block.is_multiple_of(32)
        || block > LIMIT - 32
        || fifo == 0
        || !fifo.is_multiple_of(4)
        || fifo > FIFO_LIMIT - 4
    {
        return None;
    }
    if (samples < block + 32 && block < samples + bytes)
        || (samples < fifo + 4 && fifo < samples + bytes)
        || (block < fifo + 4 && fifo < block + 32)
    {
        return None;
    }
    const PACED_WRITE: u32 = 1 << 15;
    const SINGLE_WRITE: u32 = 1 << 2;
    const INCREMENT: u32 = 1 << 12;
    const READ_128: u32 = 2 << 13;
    Some([
        PACED_WRITE | (request << 9) | SINGLE_WRITE | u32::from(interrupt),
        samples as u32,
        (samples >> 32) as u32 | INCREMENT | READ_128,
        fifo as u32,
        (fifo >> 32) as u32,
        bytes as u32,
        (block >> 5) as u32,
        0,
    ])
}

// The adapter owns one pinned ring. Each frame observes the same three
// relaxed byte loads as hdmi_audio_bcm2712.cpp at 0022adac.
pub struct Ring {
    rate: AtomicU8,
    length: AtomicU8,
    channels: AtomicU8,
}

pub struct Dma {
    pub physical: u64,
    pub fifo: u64,
    pub request: u32,
    pub interrupt: bool,
}

impl Ring {
    // Before the first start, prepare checks the largest ring size.
    pub const fn new() -> Self {
        Self {
            rate: AtomicU8::new(2),
            length: AtomicU8::new(2),
            channels: AtomicU8::new(8),
        }
    }

    #[cfg(test)]
    pub fn channels(&mut self) -> u8 {
        *self.channels.get_mut()
    }

    pub fn configure(&self, rate: u8, length: u8, channels: u8) {
        self.rate.store(rate, Ordering::Relaxed);
        self.length.store(length, Ordering::Relaxed);
        self.channels.store(channels, Ordering::Relaxed);
    }

    pub fn describe(
        &self,
        dma: Dma,
        descriptor: impl FnOnce([u32; 8]),
        write: impl FnMut(usize, u32),
    ) -> bool {
        let bytes = RING_FRAMES * u32::from(self.channels.load(Ordering::Relaxed)) * 4;
        let Some(words) = dma_block(
            dma.physical,
            dma.physical.wrapping_add(MAX_BYTES as u64),
            dma.fifo,
            dma.request,
            bytes,
            dma.interrupt,
        ) else {
            return false;
        };
        descriptor(words);
        self.silence(0..RING_FRAMES, write);
        true
    }

    pub fn silence(&self, frames: core::ops::Range<u32>, mut write: impl FnMut(usize, u32)) {
        for frame in frames {
            self.write_frame(frame, core::iter::repeat(0), &mut write);
        }
    }

    pub fn write_frame(
        &self,
        frame: u32,
        samples: impl Iterator<Item = i32>,
        mut write: impl FnMut(usize, u32),
    ) {
        let rate = self.rate.load(Ordering::Relaxed);
        let length = self.length.load(Ordering::Relaxed);
        let channels = u32::from(self.channels.load(Ordering::Relaxed));
        for (channel, sample) in samples.take(channels as usize).enumerate() {
            let encoded = subframe(sample, frame, channel as u32, rate, length);
            let index = frame.wrapping_mul(channels).wrapping_add(encoded.slot);
            write(index as usize, encoded.word);
        }
    }

    pub fn position(&self, source: u32, info: u32, base: u64) -> Option<u32> {
        dma_frame(source, info, base, self.channels.load(Ordering::Relaxed))
    }
}

fn dma_frame(source: u32, info: u32, base: u64, channels: u8) -> Option<u32> {
    let position = (u64::from(info & 0xff) << 32) | u64::from(source);
    let stride = u64::from(channels) * 4;
    let offset = position.checked_sub(base)?;
    if stride == 0 || offset > u64::from(RING_FRAMES) * stride {
        return None;
    }
    // An end-of-descriptor read before reload still belongs to the old loop.
    Some(((offset / stride) as u32).min(RING_FRAMES - 1))
}

pub struct Progress {
    pub advanced: bool,
    pub wrapped: bool,
    pub present: bool,
    pub frame: u32,
    pub elapsed_ns: u64,
}

pub fn progress(present: bool, previous: u32, position: Option<u32>, hz: u32) -> Progress {
    // A missing DMA position leaves the cursor unchanged. Only a failed
    // link or clock check makes the monitor absent.
    let frame = position.unwrap_or(previous);
    let wrapped = frame < previous;
    // Frame zero is a wrap too, with no time to subtract from the sample.
    let elapsed_ns = if wrapped && hz != 0 {
        u64::from(frame) * 1_000_000_000 / u64::from(hz)
    } else {
        0
    };
    Progress {
        advanced: frame != previous,
        wrapped,
        present,
        frame,
        elapsed_ns,
    }
}

// Work-loop and IRQ state from drivers/audio/hdmi_audio_iokit.cpp at
// 789c6344. The engine publishes startup and shutdown through running.
#[repr(C)]
pub struct Watchdog {
    pub running: AtomicU32,
    pub frame: AtomicU32,
    pub polled: AtomicU32,
    pub last_progress: AtomicU64,
    pub stall_interval: AtomicU64,
}

#[repr(C)]
pub struct Deadline {
    pub interval_ms: u32,
    pub present: bool,
}

pub fn watchdog_ms(irq: bool) -> u32 {
    if irq { 100 } else { 4 }
}

impl Watchdog {
    pub fn current_frame(&self, position: impl FnOnce() -> Option<u32>) -> u32 {
        if self.running.load(Ordering::Acquire) != 0
            && let Some(frame) = position()
        {
            return frame;
        }
        self.frame.load(Ordering::Relaxed)
    }

    pub fn update(
        &self,
        now: u64,
        progress: Progress,
        irq: impl Fn() -> bool,
        timestamp: impl FnOnce(u64),
    ) -> Deadline {
        if progress.advanced {
            self.last_progress.store(now, Ordering::Relaxed);
            if !irq() && progress.wrapped {
                timestamp(progress.elapsed_ns);
            }
            self.polled.store(progress.frame, Ordering::Relaxed);
            self.frame.store(progress.frame, Ordering::Relaxed);
        }
        // A wrap interrupt can publish a newer time after the timer sampled now.
        let last = self.last_progress.load(Ordering::Relaxed);
        let interval = self.stall_interval.load(Ordering::Relaxed);
        let delay = watchdog_ms(irq());
        let stalled = now > last && now - last >= interval;
        Deadline {
            interval_ms: if !progress.present || stalled {
                0
            } else {
                delay
            },
            present: progress.present,
        }
    }
}
