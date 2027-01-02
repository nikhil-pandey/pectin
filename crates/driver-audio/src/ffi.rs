//! C linkage for native/ and the IOAudioFamily callbacks in hdmi_audio_iokit.cpp.
//! Register and DMA mappings stay native. The packet owner holds the display
//! lock across each update.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed driver state, DMA stores and the kernel panic trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::format::{self, AudioFormat, Available, SampleRate, StreamFormat, StreamWords};

use crate::sink::{self, LpcmRates};
use crate::stream::{self, Mode, Plan, Route, Status};
use crate::transport::{self, Dma, Progress, Ring, WatchdogSample};
use crate::volume;

type Packet = [u32; 9];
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
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, advanced) == 0 && offset_of!(Progress, wrapped) == 1);
    assert!(offset_of!(Progress, elapsed_ns) == 8);
    assert!(size_of::<WatchdogSample>() == 32 && align_of::<WatchdogSample>() == 8);
    assert!(offset_of!(WatchdogSample, now) == 0 && offset_of!(WatchdogSample, last_progress) == 8);
    assert!(
        offset_of!(WatchdogSample, stall_interval) == 16
            && offset_of!(WatchdogSample, present) == 24
    );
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
/// Lend exclusive, aligned output storage.
/// Only a nonzero cursor initializes the output.
// SAFETY: add_formats uses a local record for each synchronous publication.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_next_format(
    sink: LpcmRates,
    cursor: u32,
    out: &mut MaybeUninit<Available>,
) -> u32 {
    let Some((next, available)) = format::next_format(sink, cursor) else {
        return 0;
    };
    out.write(available);
    next
}

/// # Safety
/// Supply one validated frame of at most eight channels at 16, 20 or 24
/// bits. Each input is a readable binary32 word. PCM storage must be
/// writable and aligned for i16 at 16 bits, otherwise i32. The caller
/// keeps both buffers live and free from concurrent access through return
/// and exclusively lends a disjoint, initialized eight-sample output.
// SAFETY: The IOAudioFamily callback validates the format and ring range
// before passing the corresponding offsets into the mix and PCM buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_clip_frame(
    mix: *const u8,
    pcm: *mut u8,
    channels: u32,
    depth: u8,
    applied: u32,
    target: u32,
    samples: &mut [i32; 8],
) -> u32 {
    volume::clip(
        channels,
        depth,
        applied,
        target,
        samples,
        // SAFETY: The mix may be unaligned. Read each channel before its
        // corresponding store, without creating overlapping references.
        |channel| unsafe { mix.cast::<u32>().add(channel).read_unaligned() },
        // SAFETY: The validated depth determines the PCM stride and the
        // caller lends this frame for the duration of the operation.
        |channel, value| unsafe {
            if depth == 16 {
                pcm.cast::<i16>().add(channel).write(value as i16);
            } else {
                pcm.cast::<i32>().add(channel).write(value);
            }
        },
    )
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

// SAFETY: timer_tick supplies a snapshot of the DMA cursor and format by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_progress(
    valid: bool,
    previous: u32,
    frame: u32,
    hz: u32,
) -> Progress {
    transport::progress(valid, previous, frame, hz)
}

/// # Safety
/// A non-null sample must be aligned, initialized and immutable for the call.
// SAFETY: start_engine passes null and timer_tick lends its own stack record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_watchdog_ms(
    irq: bool,
    sample: Option<&WatchdogSample>,
) -> u32 {
    transport::watchdog_ms(irq, sample)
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

// SAFETY: The driver copies the generation-checked mode and current sink.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_offered_rates(mut sink: LpcmRates, mode: Mode) -> LpcmRates {
    mode.filter_rates(&mut sink);
    sink
}

/// # Safety
/// Supply exclusive, aligned storage for a plan. Read the plan only on success.
// SAFETY: start lends its local plan and retains all register and DMA ownership.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_plan(
    sink: LpcmRates,
    mode: Mode,
    stream: StreamFormat,
    revision: u32,
    out: &mut MaybeUninit<Plan>,
) -> Status {
    match mode.plan(sink, stream, revision) {
        Ok(plan) => {
            out.write(plan);
            Status::Ready
        }
        Err(status) => status,
    }
}

// SAFETY: Only the port number, HVS revision and firmware DMA word cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_dma_route(port: u32, revision: u32, request: u32) -> Route {
    stream::dma_route(port, revision, request)
}

static RING: Ring = Ring::new();

/// # Safety
/// Lend the idle, aligned mapping of MAX_BYTES followed by a 32-byte
/// descriptor. The mapping must be writable and exclusive until return.
/// Supply the validated plan and channel count at start, or null at prepare.
// SAFETY: The driver owns the pinned ring and orders all writes before enabling DMA.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_describe(
    base: *mut u32,
    physical: u64,
    fifo: u64,
    request: u32,
    interrupt: bool,
    plan: Option<&Plan>,
    channels: u8,
) -> bool {
    if let Some(plan) = plan {
        RING.configure(plan.iec_rate, plan.word_length, channels);
    }
    let dma = Dma {
        physical,
        fifo,
        request,
        interrupt,
    };
    RING.describe(
        dma,
        |words| {
            // The descriptor follows the largest ring. Preserve the
            // native byte copy before publishing any silent subframes.
            let descriptor = base.cast::<u8>().wrapping_add(transport::MAX_BYTES);
            for (index, byte) in words.into_iter().flat_map(u32::to_ne_bytes).enumerate() {
                // SAFETY: The eight words occupy exactly 32 bytes.
                unsafe { descriptor.wrapping_add(index).write_volatile(byte) };
            }
        },
        |index, word| {
            // SAFETY: The supported channel layouts occupy at most eight
            // words per frame, all below the descriptor.
            unsafe { base.wrapping_add(index).write_volatile(word) };
        },
    )
}

/// # Safety
/// Supply a writable ring slot at a validated frame index and one disjoint
/// readable sample per active channel. Exclude competing CPU writes to this slot.
/// The driver retains its pinned mapping while the device consumes the ring.
// SAFETY: clip and erase validate the frame range and retain the samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_write_frame(base: *mut u32, frame: u32, samples: *const i32) {
    RING.write_frame(
        frame,
        // SAFETY: Read each channel once from the caller's live input.
        |channel| unsafe { samples.add(channel).read() },
        // SAFETY: Slot ordering permutes the active channels within this frame.
        |index, word| unsafe { base.wrapping_add(index).write_volatile(word) },
    );
}

// SAFETY: Only numerical addresses cross this boundary. UINT32_MAX signals failure.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_dma_frame(source: u32, info: u32, base: u64) -> u32 {
    RING.position(source, info, base).unwrap_or(u32::MAX)
}

// SAFETY: The mixer passes a scalar slider level.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_audio_gain(level: i32) -> u32 {
    volume::gain(level)
}

/// # Safety
/// Lend the initialized packet loan under the display lock.
// SAFETY: The caller holds the lock for the synchronous read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_pending(loan: &Loan) -> bool {
    loan.pending()
}

/// # Safety
/// Lend an exclusive, initialized loan and a separate, readable nine-word snapshot.
// SAFETY: The locked owner captures the suspended packet before changing any words.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_capture(
    loan: &mut Loan,
    token: u32,
    original: &Packet,
    enabled: bool,
) -> bool {
    loan.capture(token, original, enabled)
}

/// # Safety
/// Lend the initialized loan exclusively under the display lock.
// SAFETY: The locked owner records a missing snapshot synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_note_missing(loan: &mut Loan, token: u32) -> bool {
    loan.note_missing(token)
}

/// # Safety
/// Lend a readable, initialized loan and nine observed words under the display lock.
// SAFETY: The caller holds both snapshots stable during the comparison.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_matches(
    loan: &Loan,
    token: u32,
    observed: &Packet,
    enabled: bool,
) -> bool {
    loan.matches(token, observed, enabled)
}

/// # Safety
/// Lend the initialized packet loan under the display lock.
// SAFETY: The caller holds the lock for the synchronous read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_original_enabled(loan: &Loan, token: u32) -> bool {
    loan.original_enabled(token)
}

/// # Safety
/// Lend a readable loan and disjoint, writable storage for nine initialized words.
// SAFETY: The driver supplies its zero-initialized local InfoFrame under the lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_saved(loan: &Loan, token: u32, out: &mut Packet) -> bool {
    loan.saved(token, out)
}

/// # Safety
/// Lend the initialized loan exclusively under the display lock.
// SAFETY: The owner reports each word only after a confirmed write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_report_word(
    loan: &mut Loan,
    token: u32,
    index: usize,
    value: u32,
) -> bool {
    loan.report_word(token, index, value)
}

/// # Safety
/// Lend the initialized loan exclusively under the display lock.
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
/// Lend the initialized loan exclusively and nine separate, readable observed words.
// SAFETY: The owner compares both records and settles the loan under the same lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_audio_finish(
    loan: &mut Loan,
    token: u32,
    observed: &Packet,
    enabled: bool,
) -> bool {
    loan.finish(token, observed, enabled)
}

/// # Safety
/// Lend the initialized loan exclusively under the display lock.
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
/// Lend the initialized loan exclusively under the display lock.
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
