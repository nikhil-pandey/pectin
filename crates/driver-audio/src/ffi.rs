//! C linkage for native/ and the IOAudioFamily callbacks in hdmi_audio_iokit.cpp.
//! Register and DMA mappings stay native. The packet owner holds the display
//! lock across each update.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed driver state and the kernel panic trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::format::{self, AudioFormat, PcmRate, Rates, SampleRate, StreamFormat, StreamWords};
use crate::loan::Loan;
use crate::sink::{self, LpcmRates};
use crate::transport::{self, Subframe};
use crate::volume;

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
    assert!(size_of::<StreamWords>() == 24 && align_of::<StreamWords>() == 4);
    assert!(offset_of!(StreamWords, config) == 4 && offset_of!(StreamWords, mapping) == 8);
    assert!(offset_of!(StreamWords, packet) == 12 && offset_of!(StreamWords, recovery_n) == 16);
    assert!(offset_of!(StreamWords, cts) == 20);
    assert!(size_of::<PcmRate>() == 16 && align_of::<PcmRate>() == 4);
    assert!(offset_of!(PcmRate, mai_divider) == 4 && offset_of!(PcmRate, cta_bit) == 8);
    assert!(offset_of!(PcmRate, mai_code) == 9 && offset_of!(PcmRate, iec_code) == 10);
    assert!(offset_of!(PcmRate, n) == 12 && size_of::<Rates>() == 112);
    assert!(size_of::<Subframe>() == 8 && align_of::<Subframe>() == 4);
    assert!(offset_of!(Subframe, word) == 4);
    assert!(size_of::<Loan>() == 8 && align_of::<Loan>() == 4);
    assert!(offset_of!(Loan, original_enabled) == 1 && offset_of!(Loan, expected_enabled) == 2);
    assert!(offset_of!(Loan, token) == 4);
};

// SAFETY: IOAudioFamily receives the checked format record by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_format(stream: StreamFormat) -> AudioFormat {
    AudioFormat::new(stream)
}

/// # Safety
/// Lend the immutable seven-row table and any non-null request records,
/// aligned and initialized except for the optional driver tag. The candidate
/// stream must be an initialized, disjoint, exclusively writable copy.
// SAFETY: format_changed owns its stack copy throughout the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_change(
    table: &Rates,
    sink: LpcmRates,
    stream: &mut StreamFormat,
    format: Option<&AudioFormat>,
    rate: Option<&SampleRate>,
) -> bool {
    let Some(next) = format::change(table, sink, *stream, format, rate) else {
        return false;
    };
    *stream = next;
    true
}

/// # Safety
/// Lend an immutable, aligned callback format with all comparable fields set.
// SAFETY: clip and erase check PCM and stream identity and a non-null format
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

// SAFETY: Only the sink's channel/rate masks are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_speaker_channels(sink: LpcmRates) -> u32 {
    format::speaker_channels(sink)
}

/// # Safety
/// A non-null EDID must be readable and immutable through the call for
/// `length` bytes, up to the 256 blocks addressable by the base header.
// SAFETY: capture_boot_sink and reconnect_sink borrow the display's EDID buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_rates(edid: *const u8, length: usize) -> LpcmRates {
    if edid.is_null() || length < 128 {
        return LpcmRates::default();
    }
    // SAFETY: The caller supplies initialized bytes. The bound also ensures
    // the slice fits isize and no undeclared trailing data is needed.
    let bytes = unsafe { core::slice::from_raw_parts(edid, length.min(256 * 128)) };
    sink::lpcm_rates(bytes)
}

/// # Safety
/// Supply the aligned, initialized, immutable kPcmRates array. The returned
/// rate, if any, is a pointer into that array and shares its lifetime.
// SAFETY: The adapter supplies the driver’s static seven-entry table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_supported_format(
    table: &Rates,
    sink: LpcmRates,
    stream: StreamFormat,
) -> Option<&PcmRate> {
    format::supported_format(table, sink, stream)
}

/// # Safety
/// Supply the aligned, initialized, immutable kPcmRates array for this call.
// SAFETY: The adapter supplies the same static table as supported_format.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_default_format(
    table: &Rates,
    sink: LpcmRates,
) -> StreamFormat {
    format::default_format(table, sink)
}

/// # Safety
/// Supply the aligned, initialized, immutable kPcmRates array for this call.
// SAFETY: The adapter supplies the same static table as supported_format.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_fitting_rates(
    table: &Rates,
    sink: LpcmRates,
    packets: u32,
) -> LpcmRates {
    format::fitting_rates(table, sink, packets)
}

// SAFETY: The timing registers are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_packets_per_second(tmds: u32, a: u32, b: u32, depth: u32) -> u32 {
    format::packets_per_second(tmds, a, b, depth)
}

// SAFETY: Link capacity and format fields are scalar values.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_fits_link(channels: u32, hz: u32, packets: u32) -> bool {
    format::fits_link(channels, hz, packets)
}

// SAFETY: Only scalar inputs and a checked-layout result cross the boundary.
// A zero CTS signals failure. Every valid clock yields a positive CTS.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_stream_words(
    tmds_hz: u32,
    sample_hz: u32,
    n: u32,
    channels: u32,
) -> StreamWords {
    format::stream_words(tmds_hz, sample_hz, n, channels).unwrap_or_default()
}

// SAFETY: The stream supplies the sample width by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_word_length(bits: u32) -> u8 {
    transport::word_length(bits)
}

// SAFETY: The native writer receives one checked-layout slot and word by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_subframe(
    sample: i32,
    frame: u32,
    channel: u32,
    rate: u8,
    length: u8,
) -> Subframe {
    transport::subframe(sample, frame, channel, rate, length)
}

/// # Safety
/// Exclusively lend eight writable, aligned u32 words for the call.
// SAFETY: describe_ring supplies local descriptor storage and only publishes
// it to the DMA engine after a successful return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_dma_block(
    samples: u64,
    block: u64,
    fifo: u64,
    request: u32,
    bytes: u32,
    interrupt: bool,
    out: &mut MaybeUninit<[u32; 8]>,
) -> bool {
    let Some(words) = transport::dma_block(samples, block, fifo, request, bytes, interrupt) else {
        return false;
    };
    out.write(words);
    true
}

// SAFETY: Only numerical addresses cross this boundary. UINT32_MAX signals failure.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_dma_frame(source: u32, info: u32, base: u64, channels: u8) -> u32 {
    transport::dma_frame(source, info, base, channels).unwrap_or(u32::MAX)
}

// SAFETY: The mixer passes a scalar slider level.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_gain(level: i32) -> u32 {
    volume::gain(level)
}

// SAFETY: Both Q16 gains are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_approach(from: u32, to: u32) -> u32 {
    volume::approach(from, to)
}

// SAFETY: The mixer passes the binary32 word and scale by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_to_pcm(word: u32, gain: u32, bits: u32) -> i32 {
    volume::to_pcm(word, gain, bits)
}

// SAFETY: RecordLoan supplies a copy of its checked-layout metadata.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_pending(loan: Loan) -> bool {
    loan.pending()
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The locked owner captures the packet before changing any words.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_capture(loan: &mut Loan, token: u32, enabled: bool) -> bool {
    loan.capture(token, enabled)
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The locked owner records a missing snapshot synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_note_missing(loan: &mut Loan, token: u32) -> bool {
    loan.note_missing(token)
}

// SAFETY: Metadata and the comparison result are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_matches(
    loan: Loan,
    token: u32,
    enabled: bool,
    same_words: bool,
) -> bool {
    loan.matches(token, enabled, same_words)
}

// SAFETY: This query takes a snapshot of metadata by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_original_enabled(loan: Loan, token: u32) -> bool {
    loan.original_enabled(token)
}

// SAFETY: This query takes a snapshot of metadata by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_saved(loan: Loan, token: u32) -> bool {
    loan.complete_for(token)
}

// SAFETY: Only the index and extent cross the boundary with the metadata.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_report_word(
    loan: Loan,
    token: u32,
    index: usize,
    count: usize,
) -> bool {
    loan.report_word(token, index, count)
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The owner reports a confirmed flag change while holding the lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_report_enabled(
    loan: &mut Loan,
    token: u32,
    enabled: bool,
) -> bool {
    loan.report_enabled(token, enabled)
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The owner compares both records and settles the loan under the same lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_finish(
    loan: &mut Loan,
    token: u32,
    enabled: bool,
    expected: bool,
    original: bool,
) -> bool {
    loan.finish(token, enabled, expected, original)
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The owner checks the independent enable flag under the same lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_finish_missing(
    loan: &mut Loan,
    token: u32,
    enabled: bool,
) -> bool {
    loan.finish_missing(token, enabled)
}

/// # Safety
/// Lend aligned, initialized loan metadata exclusively for the call.
// SAFETY: The owner checks the current generation under the display lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_retire_if_changed(loan: &mut Loan, token: u32) -> bool {
    loan.retire_if_changed(token)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver
    // build rejects any reachable panic path.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
