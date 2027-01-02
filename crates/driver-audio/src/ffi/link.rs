// SPDX-License-Identifier: MIT
//! Native register mappings from hdmi_audio_bcm2712.cpp.

use super::callback::Callback;
use crate::format::StreamFormat;
use crate::link::diagnostics::{self, Message, Shape};
use crate::link::notifications::BootSink;
use crate::link::packet::Slot;
use crate::link::session::{self, Action, Report, Request, Session};
use crate::link::{Bank, Link, Playback, Port, Probe, Register, Registers, Running};
use crate::link::{dma, notifications};
use crate::sink::LpcmRates;
use crate::stream::Route;
use crate::transport::{Deadline, Watchdog};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use pectin_kernel_iokit::{LifetimeMutex, LockGuard};
#[cfg(target_os = "none")]
use pectin_kernel_iokit::{Mapping, Operations, UncachedDmaRegion};
#[cfg(not(target_os = "none"))]
use scripted::{Mapping, Operations, UncachedDmaRegion};

type SinkCallback = unsafe extern "C" fn(*mut c_void);
static SINK: Callback<SinkCallback> = Callback::new();
#[cfg(target_os = "none")]
type WrapCallback = unsafe extern "C" fn(*mut c_void, u64);
#[cfg(target_os = "none")]
static WRAP: Callback<WrapCallback> = Callback::new();

#[repr(C)]
struct LinkIo {
    hdmi: *mut Mapping,
    mai: *mut Mapping,
    phy: *mut Mapping,
    rate: *mut Mapping,
    packet: *mut Mapping,
    dma: *mut Mapping,
    clock: *mut Mapping,
    generation: *mut u32,
    sleep_ms: extern "C" fn(u32),
    delay_us: extern "C" fn(u32),
    boot: *mut BootSink,
    log: unsafe extern "C" fn(bool, *const c_char, Shape, *const u32, *const c_char),
    barrier: extern "C" fn(),
    map_pages: unsafe extern "C" fn(u64, u64) -> usize,
    mutex: &'static LifetimeMutex,
}

#[repr(C)]
struct TimerTick {
    now: u64,
    hz: *const u32,
    engine: *mut c_void,
    timestamp: unsafe extern "C" fn(*mut c_void, u64, u64),
}

const _: () = {
    assert!(size_of::<AtomicU64>() == 8 && align_of::<AtomicU64>() == 8);
    assert!(size_of::<Watchdog>() == 32 && align_of::<Watchdog>() == 8);
    assert!(offset_of!(Watchdog, running) == 0 && offset_of!(Watchdog, frame) == 4);
    assert!(offset_of!(Watchdog, polled) == 8 && offset_of!(Watchdog, last_progress) == 16);
    assert!(offset_of!(Watchdog, stall_interval) == 24);
    assert!(size_of::<TimerTick>() == 32 && align_of::<TimerTick>() == 8);
    assert!(offset_of!(TimerTick, now) == 0 && offset_of!(TimerTick, hz) == 8);
    assert!(offset_of!(TimerTick, engine) == 16 && offset_of!(TimerTick, timestamp) == 24);
    assert!(size_of::<Deadline>() == 8 && align_of::<Deadline>() == 4);
    assert!(offset_of!(Deadline, interval_ms) == 0 && offset_of!(Deadline, present) == 4);
    assert!(size_of::<Port>() == 64 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, hdmi) == 0 && offset_of!(Port, mai) == 8);
    assert!(offset_of!(Port, packet) == 16 && offset_of!(Port, clock) == 24);
    assert!(offset_of!(Port, phy) == 32 && offset_of!(Port, rate) == 40);
    assert!(offset_of!(Port, fifo) == 48 && offset_of!(Port, clock_gate) == 56);
    assert!(size_of::<BootSink>() == 576 && align_of::<BootSink>() == 8);
    assert!(offset_of!(BootSink, edid) == 0 && offset_of!(BootSink, length) == 512);
    assert!(offset_of!(BootSink, port) == 520 && offset_of!(BootSink, revision) == 524);
    assert!(offset_of!(BootSink, name) == 528 && offset_of!(BootSink, rates) == 560);
    assert!(size_of::<AtomicU32>() == 4 && align_of::<AtomicU32>() == 4);
    assert!(size_of::<LinkIo>() == 120 && align_of::<LinkIo>() == 8);
    assert!(offset_of!(LinkIo, hdmi) == 0 && offset_of!(LinkIo, mai) == 8);
    assert!(offset_of!(LinkIo, phy) == 16 && offset_of!(LinkIo, rate) == 24);
    assert!(offset_of!(LinkIo, packet) == 32 && offset_of!(LinkIo, dma) == 40);
    assert!(offset_of!(LinkIo, clock) == 48 && offset_of!(LinkIo, generation) == 56);
    assert!(offset_of!(LinkIo, sleep_ms) == 64 && offset_of!(LinkIo, delay_us) == 72);
    assert!(size_of::<Shape>() == 4);
    assert!(offset_of!(LinkIo, boot) == 80 && offset_of!(LinkIo, log) == 88);
    assert!(offset_of!(LinkIo, barrier) == 96 && offset_of!(LinkIo, map_pages) == 104);
    assert!(offset_of!(LinkIo, mutex) == 112);
    assert!(size_of::<Running>() == 16 && align_of::<Running>() == 4);
    assert!(offset_of!(Running, state) == 0 && offset_of!(Running, rm) == 4);
    assert!(offset_of!(Running, vco) == 8 && offset_of!(Running, gate_mask) == 12);
    // The native owner now lends opaque storage. Keep the layout from
    // native/record_loan.hpp at 5f8d7918, including the two packet snapshots.
    assert!(size_of::<Session>() == 88 && align_of::<Session>() == 4);
    assert!(offset_of!(Session, slot) == 0 && offset_of!(Session, owned) == 84);
    assert!(offset_of!(Session, ungated) == 85 && offset_of!(Session, dma_stuck) == 86);
    assert!(size_of::<Slot>() == 84 && align_of::<Slot>() == 4);
    assert!(offset_of!(Slot, loan) == 0 && offset_of!(Slot, quiesced) == 80);
    assert!(offset_of!(Slot, enable_only) == 81 && offset_of!(Slot, armed) == 82);
    assert!(size_of::<Probe>() == 40 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, hotplug) == 0 && offset_of!(Probe, scheduler) == 4);
    assert!(offset_of!(Probe, config) == 8 && offset_of!(Probe, mode) == 12);
};

impl LinkIo {
    fn lock(&self) -> Option<LockGuard<'_>> {
        // SAFETY: Only ordinary, non-recursive stream operations acquire the
        // shared display lock. The native slot and IOLock live for the boot.
        unsafe { self.mutex.acquire() }
    }

    fn mapping(&self, bank: Bank) -> *mut Mapping {
        match bank {
            Bank::Hdmi => self.hdmi,
            Bank::Mai => self.mai,
            Bank::Phy => self.phy,
            Bank::Rate => self.rate,
            Bank::Packet => self.packet,
            Bank::Dma => self.dma,
            Bank::Clock => self.clock,
        }
    }

    fn region(&self, bank: Bank) -> &Mapping {
        // SAFETY: LinkIo refers to seven static region descriptors. They
        // stay initialized even before mapping, and the driver excludes
        // replacement while any register operation is in progress.
        unsafe { &*self.mapping(bank) }
    }

    fn state(&self) -> &AtomicU32 {
        // SAFETY: The owner supplies its aligned, initialized sink state for
        // the lifetime of LinkIo. Concurrent accesses to it are 32-bit atomics.
        unsafe { AtomicU32::from_ptr(self.generation) }
    }

    fn rates(&self) -> LpcmRates {
        // SAFETY: The owner retains the initialized rate bytes. All live
        // accesses to them are atomic. Reconnect can update the adjacent
        // EDID and length independently, so borrow only this field.
        unsafe { &(*self.boot).rates }.load()
    }
}

impl Registers for LinkIo {
    fn generation(&self) -> u32 {
        self.state().load(Ordering::Acquire)
    }

    fn valid(&self, bank: Bank) -> bool {
        self.region(bank).valid()
    }

    fn read(&self, register: Register) -> u32 {
        let (bank, offset) = register.address();
        // SAFETY: The driver retains the bank for this read. The register
        // constructor checks word alignment and the bank's mapped extent.
        unsafe { self.region(bank).read32(offset as usize) }
    }

    fn write(&self, register: Register, value: u32) {
        let (bank, offset) = register.address();
        #[cfg(target_os = "none")]
        if register == dma::CS {
            // SAFETY: DMA10 CS is an aligned word in the pinned device
            // mapping. The channel accesses only the native DMA buffer.
            // An IRQ may acknowledge CS independently of the display lock.
            unsafe { self.region(bank).write_irq32(offset as usize, value) };
            return;
        }
        // SAFETY: The display lock gives the stream exclusive access to this
        // aligned register in its live bank. write32 keeps DMB ST and DSB SY.
        unsafe { self.region(bank).write32(offset as usize, value) };
    }

    fn sleep_ms(&self, ms: u32) {
        (self.sleep_ms)(ms)
    }

    fn delay_us(&self, us: u32) {
        (self.delay_us)(us)
    }

    fn port(&self) -> u32 {
        // SAFETY: The native owner sets the static port once at boot, before
        // publishing the sink. Reconnection cannot change this port.
        unsafe { (&raw const (*self.boot).port).read() }
    }

    fn log(&self, uart: bool, message: Message<'_>) {
        let (format, shape, words) = message.parts();
        let text = message
            .text()
            .map_or(core::ptr::null(), |text| text.as_ptr());
        // SAFETY: Only diagnostics constructs messages. Each shape identifies
        // a fixed format and the exact words the native template consumes.
        // The Text form also lends a static terminated string. Both
        // loggers borrow all arguments synchronously.
        unsafe { (self.log)(uart, format.as_ptr(), shape, words.as_ptr(), text) };
    }
}

/// # Safety
/// Exclusively lend initialized storage before publishing the boot sink.
/// Keep any eligible EDID readable and disjoint from the output. Supply a
/// separate monitor name readable through the first NUL or 31 bytes.
// SAFETY: capture_boot_sink checks the port and buffer size before calling.
// The primary display supplies the terminated name from its EDID record.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_capture(
    io: &LinkIo,
    port: u32,
    revision: u32,
    edid: *const u8,
    length: usize,
    monitor: *const c_char,
) -> bool {
    if edid.is_null() || !(128..=notifications::EDID_BYTES).contains(&length) {
        return false;
    }
    // SAFETY: The bounded input lives through boot capture.
    let bytes = unsafe { core::slice::from_raw_parts(edid, length) };
    // SAFETY: Only the primary display writes the unpublished boot record.
    let boot = unsafe { &mut *io.boot };
    boot.capture(io.state(), port, revision, bytes, |index| {
        // SAFETY: Capture stops at the first terminator or after 31 bytes.
        unsafe { monitor.cast::<u8>().add(index).read() }
    })
}

/// # Safety
/// Supply the shared sink word and the synchronous log sinks.
// SAFETY: The display keeps the static audio table live for the boot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_invalidate(io: &LinkIo) {
    notifications::invalidate(io, io.state());
}

/// # Safety
/// Lend a static function pointer or null to clear it. The function must
/// accept the published context through any concurrent timer teardown.
// SAFETY: IOAudioFamily registers a static refresh handler with null context.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_set_sink_callback(
    handler: Option<&'static SinkCallback>,
    context: *mut c_void,
) {
    SINK.register(handler, context);
}

/// # Safety
/// The display owner serializes updates to its saved EDID. Keep a non-null
/// candidate readable for its declared length (up to EDID_BYTES). A changed
/// candidate must be disjoint from the saved buffer. Keep the saved length
/// and bytes readable, and exclude competing accesses to the EDID and
/// length while replacing them after invalidation. Use only byte atomics
/// for the live rate masks.
// SAFETY: The primary display supplies its candidate or the identical saved
// bytes. No reference into the old EDID survives the comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_reconnect(
    io: &LinkIo,
    port: u32,
    edid: *const u8,
    length: usize,
) {
    notifications::reconnect(
        io,
        io.state(),
        port,
        || {
            if edid.is_null() || !(1..=notifications::EDID_BYTES).contains(&length) {
                return None;
            }
            // SAFETY: The display retains these initialized bytes through
            // the call and the checked bound fits in isize.
            Some(unsafe { core::slice::from_raw_parts(edid, length) })
        },
        |bytes| {
            // SAFETY: The saved length is initialized by capture at boot.
            if bytes.len() != unsafe { (&raw const (*io.boot).length).read() } {
                return false;
            }
            // SAFETY: The matching length bounds the original initialized
            // bytes. The borrow ends before the owner can replace them.
            let original = unsafe { &(*io.boot).edid };
            bytes.iter().zip(original).all(|(a, b)| a == b)
        },
        |rates, bytes| {
            // SAFETY: Only a changed, supported EDID reaches this point.
            // Its bytes are separate from the three updated sink fields.
            // The rate masks can still have readers during replacement.
            unsafe {
                notifications::replace(
                    &(*io.boot).rates,
                    &mut (*io.boot).edid,
                    &mut (*io.boot).length,
                    rates,
                    bytes,
                );
            }
        },
        || {
            SINK.deliver(|handler, context| {
                // SAFETY: Registration retains the handler and its context
                // through this synchronous refresh request.
                unsafe { handler(context) }
            });
        },
    )
}

/// # Safety
/// Retain the HDMI, PHY, rate manager and DMA mappings and the pinned ring
/// base. Supply initialized stream, cursor, IRQ and rate records on the work
/// loop. Use matching aligned atomic accesses for the shared watchdog fields.
/// The synchronous timestamp callback borrows a live IOAudioEngine.
// SAFETY: timer_tick polls a running stream before publishing the next frame.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_poll(
    io: &LinkIo,
    running: *const Running,
    base: &u64,
    watchdog: &Watchdog,
    tick: &TimerTick,
    irq: *const bool,
) -> Deadline {
    let progress = dma::poll(
        io,
        &super::RING,
        // SAFETY: The driver retains the stream snapshot after the presence probe.
        || unsafe { running.read() },
        base,
        || {
            let previous = watchdog.polled.load(Ordering::Relaxed);
            // SAFETY: The engine retains its rate for this timer tick.
            (previous, unsafe { tick.hz.read() })
        },
    );
    watchdog.update(
        tick.now,
        progress,
        // SAFETY: Interrupt setup finishes before the timer starts.
        || unsafe { irq.read() },
        // SAFETY: The engine and the timestamp callback come from timer_tick.
        |elapsed| unsafe { (tick.timestamp)(tick.engine, tick.now, elapsed) },
    )
}

/// # Safety
/// Call without holding the display lock. Lend live link mappings and a
/// separate writable output. Keep the current sink rates readable.
// SAFETY: The work loop or engine setup supplies the rate record.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_offered_rates(
    io: &LinkIo,
    out: *mut MaybeUninit<LpcmRates>,
) -> bool {
    // As in hdmi_audio_bcm2712.cpp at d5565395, sample the generation
    // even when the initial lock allocation failed.
    let lock = io.lock();
    let state = io.generation();
    let Some(_guard) = lock else { return false };
    let link = Link { io, state };
    let Some(filtered) = link.offered_rates(|| io.rates()) else {
        return false;
    };
    // SAFETY: The caller lends the output exclusively for this write.
    let offered = unsafe { &mut *out }.write(LpcmRates::default());
    // Whole-record copies reach a freestanding memcpy that uses XNU's x18.
    for (row, input) in offered.rates.iter_mut().zip(&filtered.rates) {
        *row = *input;
    }
    true
}

/// # Safety
/// Keep DMA, MAI and HDMI mapped. Supply the running generation and
/// synchronous log sinks throughout the snapshot and publication.
// SAFETY: Transport diagnostics borrow the active work loop's state.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_fault(io: &LinkIo, active: bool, state: *const u32) {
    // SAFETY: Reload the running word independently for each presence
    // and generation check, including after the first pair of log calls.
    diagnostics::fault(io, active, || unsafe { state.read() });
}

/// # Safety
/// Supply the initialized link and its shared generation word.
// SAFETY: The driver retains the generation throughout preparation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_channel(io: &LinkIo) -> u32 {
    // UINT32_MAX stops preparation before the firmware lookup or mapping.
    dma::channel(io.generation()).unwrap_or(u32::MAX)
}

/// # Safety
/// Lend seven distinct writable mapping records exclusively during startup.
/// Use the selected BCM2712 port and map complete pages for the boot. Lend
/// the initialized route and sole owning, idle or empty DMA region exclusively.
/// The supplied operations must pin an aligned, writable mapping covering
/// the requested length. IRQ registration must not touch this buffer.
// SAFETY: The owner supplies the static register bank and synchronous page
// mapper before installing the interrupt or publishing a stream.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_prepare(
    io: &LinkIo,
    route: &mut Route,
    region: &mut UncachedDmaRegion,
    ops: &Operations,
    revision: u32,
    port: &Port,
    request: u32,
    setup_irq: extern "C" fn() -> bool,
) -> bool {
    if !port.map(|bank, address, bytes| {
        // SAFETY: Only boot preparation updates the seven static descriptors.
        let mapping = unsafe { &mut *io.mapping(bank) };
        // SAFETY: Mapping supplies an aligned base and complete 16 KiB pages.
        mapping.map(address, bytes, |start, length| unsafe {
            (io.map_pages)(start, length)
        })
    }) {
        return false;
    }
    let setup = dma::Setup {
        revision,
        fifo: port.fifo,
        request,
    };
    dma::prepare(
        io,
        route,
        setup,
        |bytes, alignment| {
            #[cfg(target_os = "none")]
            // SAFETY: The owner provides the idle region and matching operations.
            let pinned = unsafe { ops.allocate_uncached(region, bytes, alignment) };
            #[cfg(not(target_os = "none"))]
            let pinned = ops.pin(region, bytes, alignment);
            if !pinned {
                return None;
            }
            let output = super::Output {
                ring: &super::RING,
                base: region.address as *mut u32,
            };
            Some(dma::Pinned {
                physical: region.physical,
                // SAFETY: The pin covers the ring and trailing descriptor.
                describe: move |dma| unsafe { output.describe(dma) },
                release: || {
                    #[cfg(target_os = "none")]
                    // SAFETY: Only a failed description releases this idle pin.
                    unsafe {
                        ops.release_uncached(region)
                    };
                    #[cfg(not(target_os = "none"))]
                    region.release();
                },
            })
        },
        || setup_irq(),
        || (io.barrier)(),
    )
}

/// # Safety
/// Supply a static function pointer and an engine context that remains
/// usable by the interrupt handler while playback is running.
// SAFETY: The callback tests the running flag before using the engine.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_set_wrap_callback(
    handler: &'static WrapCallback,
    context: *mut c_void,
) {
    WRAP.register(Some(handler), context);
}

/// # Safety
/// Keep the DMA10 device mapping and interrupt-safe time source live.
// SAFETY: The handler is registered after mapping the channel for the boot.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_acknowledge(io: &LinkIo, now: extern "C" fn() -> u64) {
    if dma::acknowledge(io) {
        let timestamp = now();
        WRAP.deliver(|handler, context| {
            // SAFETY: IOAudioFamily publishes the engine with its static
            // handler before starting the channel.
            unsafe { handler(context, timestamp) }
        });
    }
}

/// # Safety
/// Supply shared atomic watchdog state. While running, retain the active
/// channel mapping and pinned physical base.
// SAFETY: IOAudioFamily may request the published frame even while stopped.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_dma_frame(
    io: &LinkIo,
    base: *const u64,
    watchdog: &Watchdog,
) -> u32 {
    watchdog.current_frame(|| {
        // SAFETY: The running acquire precedes the pinned address read.
        dma::frame(io, &super::RING, unsafe { base.read() })
    })
}

/// # Safety
/// Call without holding the display lock. Protect the aligned, initialized
/// session with that lock. Its original all-zero storage is valid for every field
/// (integer, boolean or array). Preserve the contents between calls.
/// Retain the boot port, revision, DMA route and pinned descriptor. Keep
/// the format and IRQ flag readable through the first stream probe. Lend
/// the previous running snapshot and storage to replace it before acquisition.
/// For a valid ring, keep all mappings live and disjoint. The ring must
/// provide MAX_BYTES plus 32 aligned descriptor bytes with no competing
/// writers on acquisition. An invalid ring pointer is never accessed.
/// The caller serializes stream changes. Callbacks can observe the running
/// generation but must not touch the session or ring.
// SAFETY: The owner retains the buffer and immutable port table under the lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_start(
    io: &LinkIo,
    running: *mut Running,
    session: *mut Session,
    ports: &[Port; 2],
    route: *const Route,
    region: *const UncachedDmaRegion,
    format: *const StreamFormat,
    irq: *const bool,
) -> bool {
    let Some(_guard) = io.lock() else {
        return false;
    };
    // hdmi_audio_bcm2712.cpp at 47c71a1b acquires the generation before
    // reading the boot port, stream format and pinned buffer.
    let state = io.generation();
    let Some(port) = ports.get(io.port() as usize) else {
        return false;
    };
    // SAFETY: Borrow protected storage only after acquiring the shared lock.
    // The session is exclusive and both prepared descriptors remain stable.
    let (session, route, region) = unsafe { (&mut *session, &*route, &*region) };
    #[cfg(target_os = "none")]
    let ring_valid = region.descriptor.is_some() && region.physical != 0 && region.address != 0;
    #[cfg(not(target_os = "none"))]
    let ring_valid = region.physical != 0;
    let request = Request {
        state,
        // SAFETY: Like the port, the revision is fixed at boot.
        revision: unsafe { (&raw const (*io.boot).revision).read() },
        gate_mask: port.clock_gate,
        config: route.config,
        // SAFETY: Copy the caller's format before any native callback.
        format: unsafe { format.read() },
        physical: region.physical,
        fifo: port.fifo,
        dreq: route.dreq,
        // SAFETY: IRQ registration has finished before a stream starts.
        interrupt: unsafe { irq.read() },
        ring_valid,
    };
    // SAFETY: Copy the previous stream before any callback. Keep no borrow
    // across register access because native notifications can inspect it.
    let previous = unsafe { running.read() };
    let mut report = Report::default();
    let started = Playback::new(io, previous).launch(
        session,
        &request,
        || io.rates(),
        |current| {
            // SAFETY: Publish at the original handoff, before acquiring the gate.
            unsafe { running.write(current) };
        },
        |plan| {
            let dma = request.configure(&super::RING, plan);
            let output = super::Output {
                ring: &super::RING,
                base: region.address as *mut u32,
            };
            // SAFETY: The newly acquired stream owns the full pinned mapping.
            if !unsafe { output.describe(dma) } {
                return false;
            }
            (io.barrier)();
            true
        },
        &mut report,
    );
    // SAFETY: The owner retains the running record under the display lock
    // until the final generation check or rollback has completed.
    session::finish_launch(io, session, &request, started, &report, || unsafe {
        running.read()
    })
}

/// # Safety
/// Call without holding the display lock. Protect the initialized session,
/// stream and route with that lock. Keep all mappings live and exclude
/// callback access to the borrowed session.
// SAFETY: The owner retains the pinned buffer even after a failed reset.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_finish(
    io: &LinkIo,
    running: *const Running,
    session: *mut Session,
    route: *const Route,
    action: u32,
) -> bool {
    let Some(_guard) = io.lock() else {
        return false;
    };
    // Decode the fixed-width Action from native/format.hpp before
    // granting access to the stream or its channel.
    let action = match action {
        0 => Action::Stop,
        1 => Action::Transport,
        _ => return false,
    };
    // SAFETY: The guard excludes other users of the session. Copy the
    // stream and route before any register or logging callbacks.
    let (running, session, config) = unsafe { (running.read(), &mut *session, (*route).config) };
    Playback::new(io, running).finish(session, config, action)
}

// Hosted audio links use the native register script in
// tests/drivers/hdmi_audio_mock/platform.hpp, with no device mappings.
#[cfg(not(target_os = "none"))]
mod scripted {
    use core::mem::offset_of;

    // The slot fixture lends its exact-size, page-aligned array. It has
    // no IOKit descriptor and no page rounding at either end of the ring.
    #[repr(C)]
    pub(super) struct Operations {
        address: *mut u32,
        bytes: usize,
        alignment: usize,
        physical: u64,
    }

    #[repr(C)]
    pub(super) struct UncachedDmaRegion {
        pub(super) physical: u64,
        pub(super) address: usize,
    }

    const _: () = {
        assert!(size_of::<Operations>() == 32 && align_of::<Operations>() == 8);
        assert!(offset_of!(Operations, address) == 0 && offset_of!(Operations, bytes) == 8);
        assert!(offset_of!(Operations, alignment) == 16 && offset_of!(Operations, physical) == 24);
        assert!(size_of::<UncachedDmaRegion>() == 16 && align_of::<UncachedDmaRegion>() == 8);
        assert!(
            offset_of!(UncachedDmaRegion, physical) == 0
                && offset_of!(UncachedDmaRegion, address) == 8
        );
    };

    impl Operations {
        pub(super) fn pin(
            &self,
            region: &mut UncachedDmaRegion,
            bytes: usize,
            alignment: usize,
        ) -> bool {
            if bytes > self.bytes || alignment != self.alignment {
                return false;
            }
            region.physical = self.physical;
            region.address = self.address as usize;
            true
        }
    }

    impl UncachedDmaRegion {
        pub(super) fn release(&mut self) {
            self.physical = 0;
            self.address = 0;
        }
    }

    #[repr(C)]
    pub(super) struct Mapping {
        window: pectin_kernel_iokit::Mapping,
        read: unsafe extern "C" fn(*const Mapping, u32) -> u32,
        write: unsafe extern "C" fn(*const Mapping, u32, u32),
    }

    const _: () = {
        assert!(size_of::<Mapping>() == 32 && align_of::<Mapping>() == 8);
        assert!(offset_of!(Mapping, window) == 0);
        assert!(offset_of!(Mapping, read) == 16 && offset_of!(Mapping, write) == 24);
    };

    impl Mapping {
        pub(super) fn map(
            &mut self,
            address: u64,
            bytes: usize,
            map_pages: impl FnOnce(u64, u64) -> usize,
        ) -> bool {
            self.window.map(address, bytes, map_pages)
        }

        pub(super) fn valid(&self) -> bool {
            self.window.valid()
        }

        pub(super) unsafe fn read32(&self, offset: usize) -> u32 {
            // SAFETY: The fixture checks the offset, then reads its register
            // script. The physical address is never dereferenced.
            unsafe { (self.read)(self, offset as u32) }
        }

        pub(super) unsafe fn write32(&self, offset: usize, value: u32) {
            // SAFETY: The fixture checks the lock and the offset before writing.
            unsafe { (self.write)(self, offset as u32, value) }
        }
    }
}
