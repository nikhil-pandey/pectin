// SPDX-License-Identifier: MIT
//! Native register mappings from hdmi_audio_bcm2712.cpp.

use crate::link::diagnostics::{self, Message, Shape};
use crate::link::notifications::BootSink;
use crate::link::packet::Slot;
use crate::link::session::{self, Action, Report, Request, Session};
use crate::link::{Bank, Link, Playback, Probe, Register, Registers, Running};
use crate::link::{dma, notifications};
use crate::sink::LpcmRates;
use crate::stream::Route;
use crate::transport::{Deadline, Watchdog};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
#[cfg(target_os = "none")]
use pectin_kernel_iokit::{Mapping, Operations, UncachedDmaRegion};
#[cfg(not(target_os = "none"))]
use scripted::{Mapping, Operations, UncachedDmaRegion};

#[repr(C)]
struct LinkIo {
    hdmi: *const Mapping,
    mai: *const Mapping,
    phy: *const Mapping,
    rate: *const Mapping,
    packet: *const Mapping,
    dma: *const Mapping,
    clock: *const Mapping,
    generation: *mut u32,
    sleep_ms: extern "C" fn(u32),
    delay_us: extern "C" fn(u32),
    port: *const u32,
    log: unsafe extern "C" fn(bool, *const c_char, Shape, *const u32, *const c_char),
    barrier: extern "C" fn(),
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
    assert!(size_of::<dma::Window>() == 16 && align_of::<dma::Window>() == 8);
    assert!(offset_of!(dma::Window, address) == 0 && offset_of!(dma::Window, size) == 8);
    assert!(offset_of!(dma::Window, channel) == 12);
    assert!(size_of::<BootSink>() == 576 && align_of::<BootSink>() == 8);
    assert!(offset_of!(BootSink, edid) == 0 && offset_of!(BootSink, length) == 512);
    assert!(offset_of!(BootSink, port) == 520 && offset_of!(BootSink, revision) == 524);
    assert!(offset_of!(BootSink, name) == 528 && offset_of!(BootSink, rates) == 560);
    assert!(size_of::<AtomicU32>() == 4 && align_of::<AtomicU32>() == 4);
    assert!(size_of::<LinkIo>() == 104 && align_of::<LinkIo>() == 8);
    assert!(offset_of!(LinkIo, hdmi) == 0 && offset_of!(LinkIo, mai) == 8);
    assert!(offset_of!(LinkIo, phy) == 16 && offset_of!(LinkIo, rate) == 24);
    assert!(offset_of!(LinkIo, packet) == 32 && offset_of!(LinkIo, dma) == 40);
    assert!(offset_of!(LinkIo, clock) == 48 && offset_of!(LinkIo, generation) == 56);
    assert!(offset_of!(LinkIo, sleep_ms) == 64 && offset_of!(LinkIo, delay_us) == 72);
    assert!(size_of::<Shape>() == 4);
    assert!(offset_of!(LinkIo, port) == 80 && offset_of!(LinkIo, log) == 88);
    assert!(offset_of!(LinkIo, barrier) == 96);
    assert!(size_of::<Running>() == 16 && align_of::<Running>() == 4);
    assert!(offset_of!(Running, state) == 0 && offset_of!(Running, rm) == 4);
    assert!(offset_of!(Running, vco) == 8 && offset_of!(Running, gate_mask) == 12);
    assert!(size_of::<Request>() == 48 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, state) == 0 && offset_of!(Request, revision) == 4);
    assert!(offset_of!(Request, gate_mask) == 8 && offset_of!(Request, config) == 12);
    assert!(offset_of!(Request, format) == 16 && offset_of!(Request, physical) == 24);
    assert!(offset_of!(Request, fifo) == 32 && offset_of!(Request, dreq) == 40);
    assert!(offset_of!(Request, interrupt) == 44 && offset_of!(Request, ring_valid) == 45);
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
    fn region(&self, bank: Bank) -> &Mapping {
        let mapping = match bank {
            Bank::Hdmi => self.hdmi,
            Bank::Mai => self.mai,
            Bank::Phy => self.phy,
            Bank::Rate => self.rate,
            Bank::Packet => self.packet,
            Bank::Dma => self.dma,
            Bank::Clock => self.clock,
        };
        // SAFETY: LinkIo refers to seven static region descriptors. They
        // stay initialized even before mapping, and the driver excludes
        // replacement while any register operation is in progress.
        unsafe { &*mapping }
    }

    fn state(&self) -> &AtomicU32 {
        // SAFETY: The owner supplies its aligned, initialized sink state for
        // the lifetime of LinkIo. Concurrent accesses to it are 32-bit atomics.
        unsafe { AtomicU32::from_ptr(self.generation) }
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
        unsafe { self.port.read() }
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
    boot: &mut BootSink,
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
    boot.capture(port, revision, bytes, |index| {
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
/// The display owner serializes updates to its saved EDID. Keep a non-null
/// candidate readable for its declared length (up to EDID_BYTES). A changed
/// candidate must be disjoint from the saved buffer. Keep the saved length
/// and bytes readable and lend the replacement callback until return.
// SAFETY: The primary display supplies its candidate or the identical saved
// bytes. No reference into the old EDID survives the comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_reconnect(
    io: &LinkIo,
    port: u32,
    edid: *const u8,
    length: usize,
    saved: *const u8,
    saved_length: *const usize,
    replace: unsafe extern "C" fn(LpcmRates, *const u8, usize),
) -> bool {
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
            if bytes.len() != unsafe { saved_length.read() } {
                return false;
            }
            // SAFETY: The matching length bounds the original initialized
            // bytes. The borrow ends before the owner can replace them.
            let original = unsafe { core::slice::from_raw_parts(saved, bytes.len()) };
            bytes.iter().zip(original).all(|(a, b)| a == b)
        },
        |rates| {
            // SAFETY: Only a changed, supported EDID reaches this callback.
            // The owner copies the rates and the separate validated bytes.
            unsafe { replace(rates, edid, length) };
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
/// Lend live link mappings and a separate writable output under the display
/// lock. Keep the current sink rates readable after the final generation check.
// SAFETY: offered_rates excludes display mode changes until this call returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_offered_rates(
    io: &LinkIo,
    state: u32,
    rates: *const LpcmRates,
    out: &mut MaybeUninit<LpcmRates>,
) -> bool {
    let link = Link { io, state };
    let Some(filtered) = link.offered_rates(|| {
        // SAFETY: The locked owner retains the rates for the confirmed generation.
        unsafe { rates.read() }
    }) else {
        return false;
    };
    let offered = out.write(LpcmRates::default());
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

// SAFETY: The driver passes the acquired sink state by value. A zero-sized
// window stops preparation before the firmware lookup or any mapping.
#[unsafe(no_mangle)]
extern "C" fn pectin_audio_window(state: u32) -> dma::Window {
    dma::window(state)
}

/// # Safety
/// Lend the initialized boot route and sole owning, idle or empty region
/// exclusively. Keep the register mappings and synchronous callbacks live.
/// The supplied operations must pin an aligned, writable mapping covering
/// the requested length. IRQ registration must not touch this buffer.
// SAFETY: The owner maps all seven regions before starting DMA preparation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_prepare(
    io: &LinkIo,
    route: &mut Route,
    region: &mut UncachedDmaRegion,
    ops: &Operations,
    revision: u32,
    fifo: u64,
    request: u32,
    setup_irq: extern "C" fn() -> bool,
) -> bool {
    let setup = dma::Setup {
        revision,
        fifo,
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
/// Keep the DMA10 device mapping live for the interrupt handler.
// SAFETY: The handler is registered after mapping the channel for the boot.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_acknowledge(io: &LinkIo) -> bool {
    dma::acknowledge(io)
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
/// Hold the display lock and exclusively lend the aligned, initialized
/// session. Its original all-zero storage is valid for every field
/// (integer, boolean or array). Preserve the contents between calls.
/// Keep the request, sink rates and previous running snapshot
/// readable, and lend storage to replace that snapshot before acquisition.
/// For a valid ring, keep all mappings live and disjoint. The ring must
/// provide MAX_BYTES plus 32 aligned descriptor bytes with no competing
/// writers on acquisition. An invalid ring pointer is never accessed.
/// The caller serializes stream changes. Callbacks can observe the running
/// generation but must not touch the session or ring.
// SAFETY: The owner supplies the pinned buffer's validity under the lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_start(
    io: &LinkIo,
    running: *mut Running,
    session: &mut Session,
    request: &Request,
    rates: *const LpcmRates,
    ring: *mut u32,
) -> bool {
    // SAFETY: Copy the previous stream before any callback. Keep no borrow
    // across register access because native notifications can inspect it.
    let previous = unsafe { running.read() };
    let mut report = Report::default();
    let started = Playback::new(io, previous).launch(
        session,
        request,
        || {
            // SAFETY: Read the locked sink only after a successful probe.
            unsafe { rates.read() }
        },
        |current| {
            // SAFETY: Publish at the original handoff, before acquiring the gate.
            unsafe { running.write(current) };
        },
        |plan| {
            let dma = request.configure(&super::RING, plan);
            let output = super::Output {
                ring: &super::RING,
                base: ring,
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
    session::finish_launch(io, session, request, started, &report, || unsafe {
        running.read()
    })
}

/// # Safety
/// Exclusively lend the initialized session under the display lock. Keep all
/// mappings live and exclude callback access to the borrowed session.
// SAFETY: The owner retains the pinned buffer even after a failed reset.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_audio_finish(
    io: &LinkIo,
    running: Running,
    session: &mut Session,
    config: u32,
    action: u32,
) -> bool {
    // Decode the fixed-width Action from native/format.hpp before
    // granting access to the stream or its channel.
    let action = match action {
        0 => Action::Stop,
        1 => Action::Transport,
        _ => return false,
    };
    Playback::new(io, running).finish(session, config, action)
}

// Hosted audio links use the native register script in
// tests/drivers/hdmi_audio_mock/platform.hpp, with no device mappings.
#[cfg(not(target_os = "none"))]
mod scripted {
    use core::ffi::c_void;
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
        region: *const c_void,
        valid: unsafe extern "C" fn(*const c_void) -> bool,
        read: unsafe extern "C" fn(*const c_void, u32) -> u32,
        write: unsafe extern "C" fn(*const c_void, u32, u32),
    }

    const _: () = {
        assert!(size_of::<Mapping>() == 32 && align_of::<Mapping>() == 8);
        assert!(offset_of!(Mapping, region) == 0 && offset_of!(Mapping, valid) == 8);
        assert!(offset_of!(Mapping, read) == 16 && offset_of!(Mapping, write) == 24);
    };

    impl Mapping {
        pub(super) fn valid(&self) -> bool {
            // SAFETY: The fixture embeds the table in its static region.
            unsafe { (self.valid)(self.region) }
        }

        pub(super) unsafe fn read32(&self, offset: usize) -> u32 {
            // SAFETY: The caller selects an aligned in-range u32 offset.
            unsafe { (self.read)(self.region, offset as u32) }
        }

        pub(super) unsafe fn write32(&self, offset: usize, value: u32) {
            // SAFETY: The caller holds the lock for the checked u32 store.
            unsafe { (self.write)(self.region, offset as u32, value) }
        }
    }
}
