//! C linkage for native/ and the IOAudioFamily callbacks in hdmi_audio_iokit.cpp.
//! Register and DMA mappings stay native. The packet owner holds the display
//! lock across each update.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed driver state, DMA stores and the kernel panic trap"
)]

mod link;
#[cfg(test)]
pub(crate) mod mapped;

use core::mem::{align_of, offset_of, size_of};

use crate::format::{
    self, AudioFormat, Available, SampleRate, Speakers, StreamFormat, StreamWords,
};

use crate::sink::LpcmRates;
use crate::stream::{self, Mode, Plan, Route};
use crate::transport::{self, Dma, Ring};
use crate::volume::Controls;

type Loan = crate::loan::Loan<9>;

const _: () = {
    assert!(size_of::<LpcmRates>() == 9 && align_of::<LpcmRates>() == 1);
    assert!(size_of::<StreamFormat>() == 8 && align_of::<StreamFormat>() == 4);
    assert!(offset_of!(StreamFormat, channels) == 4 && offset_of!(StreamFormat, bits) == 5);
    assert!(size_of::<AudioFormat>() == 24 && align_of::<AudioFormat>() == 4);
    assert!(offset_of!(AudioFormat, channels) == 0 && offset_of!(AudioFormat, format) == 4);
    assert!(offset_of!(AudioFormat, representation) == 8 && offset_of!(AudioFormat, depth) == 12);
    assert!(offset_of!(AudioFormat, width) == 13 && offset_of!(AudioFormat, alignment) == 14);
    assert!(offset_of!(AudioFormat, byte_order) == 15 && offset_of!(AudioFormat, mixable) == 16);
    assert!(offset_of!(AudioFormat, driver_tag) == 20);
    assert!(size_of::<SampleRate>() == 8 && align_of::<SampleRate>() == 4);
    assert!(offset_of!(SampleRate, whole) == 0 && offset_of!(SampleRate, fraction) == 4);
    assert!(size_of::<Available>() == 32 && align_of::<Available>() == 4);
    assert!(offset_of!(Available, format) == 0 && offset_of!(Available, rate) == 24);
    assert!(size_of::<Speakers>() == 12 && align_of::<Speakers>() == 4);
    assert!(offset_of!(Speakers, channels) == 0 && offset_of!(Speakers, labels) == 4);
    assert!(size_of::<StreamWords>() == 24 && align_of::<StreamWords>() == 4);
    assert!(offset_of!(StreamWords, config) == 4 && offset_of!(StreamWords, mapping) == 8);
    assert!(offset_of!(StreamWords, packet) == 12 && offset_of!(StreamWords, recovery_n) == 16);
    assert!(offset_of!(StreamWords, cts) == 20);
    assert!(size_of::<Mode>() == 28 && align_of::<Mode>() == 4);
    assert!(offset_of!(Mode, rm) == 0 && offset_of!(Mode, reference) == 4);
    assert!(offset_of!(Mode, post) == 8 && offset_of!(Mode, vco) == 12);
    assert!(offset_of!(Mode, horizontal_a) == 16 && offset_of!(Mode, horizontal_b) == 20);
    assert!(offset_of!(Mode, depth) == 24);
    assert!(size_of::<Plan>() == 80 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, words) == 0 && offset_of!(Plan, tmds) == 24);
    assert!(offset_of!(Plan, divider) == 28 && offset_of!(Plan, pcm) == 32);
    assert!(offset_of!(Plan, thresholds) == 36 && offset_of!(Plan, info) == 40);
    assert!(offset_of!(Plan, iec_rate) == 76 && offset_of!(Plan, word_length) == 77);
    assert!(size_of::<Route>() == 8 && align_of::<Route>() == 4);
    assert!(offset_of!(Route, dreq) == 0 && offset_of!(Route, config) == 4);
    assert!(size_of::<Loan>() == 80 && align_of::<Loan>() == 4);
    assert!(offset_of!(Loan, original_enabled) == 1 && offset_of!(Loan, expected_enabled) == 2);
    assert!(offset_of!(Loan, token) == 4);
    assert!(offset_of!(Loan, original) == 8 && offset_of!(Loan, expected) == 44);
};

// SAFETY: IOAudioFamily receives the checked format record by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_format(stream: StreamFormat) -> AudioFormat {
    AudioFormat::new(stream)
}

/// # Safety
/// Keep the engine's rate masks initialized and readable on the work loop.
/// The synchronous callback must borrow each format only until it returns.
// SAFETY: publish_formats supplies the engine's static rates and a callback
// forwarding the same sample rate pointer as both IOAudioFamily bounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_publish_formats(
    rates: *const LpcmRates,
    add: unsafe extern "C" fn(*const Available),
) -> Speakers {
    format::publish_formats(
        // SAFETY: No borrow of the engine's masks spans a native call.
        || unsafe { rates.read() },
        // SAFETY: The initialized format and sample rate live through add.
        |available| unsafe { add(available) },
    )
}

/// # Safety
/// The negotiated stream has at most eight channels at 16, 20 or 24 bits.
/// Lend the callback format separately. For a matching, in-bounds request
/// the mix and PCM buffers cover the range starting at frame zero. Each input
/// is a readable binary32 word. PCM storage is writable and aligned for i16
/// at 16 bits, otherwise i32. Pin the aligned DMA ring and exclude competing
/// CPU writes to these frames. Complete successful stores with a system barrier.
// SAFETY: The callback checks mix, PCM and stream identity and the format
// pointer before entering. Reject invalid formats and ranges before any access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_clip(
    base: *mut u32,
    mix: *const u8,
    pcm: *mut u8,
    first: u32,
    count: u32,
    format: &AudioFormat,
    stream: StreamFormat,
) -> bool {
    if !format.valid_buffer(stream, first, count) {
        return false;
    }
    let output = Output { ring: &RING, base };
    // SAFETY: The checked range fits the negotiated stream and pinned ring.
    unsafe { output.clip(mix, pcm, first..first + count, format, &CONTROLS) };
    true
}

/// # Safety
/// Lend any non-null request records,
/// aligned and initialized except for the optional driver tag. The candidate
/// stream must be an initialized, disjoint, exclusively writable copy.
// SAFETY: format_changed owns its stack copy throughout the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_change(
    sink: LpcmRates,
    stream: &mut StreamFormat,
    format: Option<&AudioFormat>,
    rate: Option<&SampleRate>,
    timer_armed: bool,
) -> format::Change {
    format::change(sink, stream, format, rate, timer_armed)
}

// SAFETY: The native engine supplies DMA interrupt availability by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_watchdog_ms(irq: bool) -> u32 {
    transport::watchdog_ms(irq)
}

/// # Safety
/// Lend an immutable, aligned callback format with all comparable fields set.
// SAFETY: erase checks PCM and stream identity and a non-null format
// before borrowing the record. No sample storage crosses this boundary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_valid_buffer(
    format: &AudioFormat,
    stream: StreamFormat,
    first: u32,
    count: u32,
) -> bool {
    format.valid_buffer(stream, first, count)
}

// SAFETY: The IOAudioFamily callback copies both records by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_supported_format(sink: LpcmRates, stream: StreamFormat) -> bool {
    format::supported_format(sink, stream).is_some()
}

// SAFETY: The callback and the driver exchange only value records.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_default_format(sink: LpcmRates) -> StreamFormat {
    format::default_format(sink)
}

// SAFETY: Only the port number, HVS revision and firmware DMA word cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_dma_route(port: u32, revision: u32, request: u32) -> Route {
    stream::dma_route(port, revision, request)
}

static RING: Ring = Ring::new();
static CONTROLS: Controls = Controls::new();

/// # Safety
/// Lend the idle, aligned mapping of MAX_BYTES followed by a 32-byte
/// descriptor. The mapping must be writable and exclusive until return.
// SAFETY: The driver owns the pinned ring and orders all writes before enabling DMA.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_describe(
    base: *mut u32,
    physical: u64,
    fifo: u64,
    request: u32,
    interrupt: bool,
) -> bool {
    let dma = Dma {
        physical,
        fifo,
        request,
        interrupt,
    };
    let output = Output { ring: &RING, base };
    // SAFETY: The caller retains the exclusive descriptor and ring mapping.
    unsafe { output.describe(dma) }
}

struct Output<'a> {
    ring: &'a Ring,
    base: *mut u32,
}

impl Output<'_> {
    /// # Safety
    /// Lend the mix and PCM as in pectin_audio_clip. The ring must
    /// match the validated format and cover the full range of frames.
    unsafe fn clip(
        &self,
        mix: *const u8,
        pcm: *mut u8,
        frames: core::ops::Range<u32>,
        format: &AudioFormat,
        controls: &Controls,
    ) {
        controls.clip(
            format,
            frames,
            // SAFETY: The mix may be unaligned. Read each channel before its
            // corresponding store, without creating overlapping references.
            |index| unsafe { mix.cast::<u32>().add(index).read_unaligned() },
            // SAFETY: The validated depth determines the PCM stride and the
            // caller lends this frame for the duration of the operation.
            |index, value| unsafe {
                if format.depth == 16 {
                    pcm.cast::<i16>().add(index).write(value as i16);
                } else {
                    pcm.cast::<i32>().add(index).write(value);
                }
            },
            |frame, samples| {
                self.ring.write_frame(
                    frame,
                    samples.iter().copied(),
                    // SAFETY: The active layout permutes slots within this frame.
                    |index, word| unsafe { self.base.wrapping_add(index).write_volatile(word) },
                );
            },
        );
    }

    /// # Safety
    /// Supply the exclusive, aligned mapping of MAX_BYTES plus a 32-byte
    /// descriptor. The caller completes the writes with a system barrier.
    unsafe fn describe(&self, dma: Dma) -> bool {
        self.ring.describe(
            dma,
            |words| {
                // The descriptor follows the largest ring. Preserve the
                // native byte copy before publishing any silent subframes.
                let descriptor = self.base.cast::<u8>().wrapping_add(transport::MAX_BYTES);
                for (index, byte) in words.into_iter().flat_map(u32::to_ne_bytes).enumerate() {
                    // SAFETY: The eight words occupy exactly 32 bytes.
                    unsafe { descriptor.wrapping_add(index).write_volatile(byte) };
                }
            },
            |index, word| {
                // SAFETY: The supported channel layouts occupy at most eight
                // words per frame, all below the descriptor.
                unsafe { self.base.wrapping_add(index).write_volatile(word) };
            },
        )
    }
}

/// # Safety
/// Retain the pinned, aligned ring, supply a validated range and exclude
/// competing CPU writes to those frames. Complete the stores with a barrier.
// SAFETY: The engine validates the range and erases its PCM buffer first.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_erase(base: *mut u32, first: u32, count: u32) {
    RING.silence(first..first + count, |index, word| {
        // SAFETY: Slot ordering permutes the active channels within this frame.
        unsafe { base.wrapping_add(index).write_volatile(word) };
    });
}

// SAFETY: IOAudioFamily passes a scalar slider level.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_volume(level: i32) -> bool {
    CONTROLS.set_volume(level)
}

// SAFETY: IOAudioFamily passes a scalar mute setting.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_mute(muted: i32) {
    CONTROLS.set_mute(muted)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver
    // build rejects any reachable panic path.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
