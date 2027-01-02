// SPDX-License-Identifier: MIT
//! Synchronous link synthesis ABI declared by native/link_policy.hpp.
#![allow(unsafe_code, reason = "C linkage and borrowed native images")]

use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::sync::atomic::AtomicU32;

use crate::ddc;
use crate::link::apertures::Mapper;
use crate::link::completion::{self, ModeSetResult, Waits};
use crate::link::drive::{Engine, Port, Target, Values};
use crate::link::prepare::Session;
use crate::link::selection::Setup;
use crate::link::sink::State;
use crate::link::{self, AviImage, Channel, Plan, Plane, Raster, Rates};
use crate::link::{phy, pipeline};
use crate::modes::Timing;
use pectin_kernel_io_pages::IoPages;
use pectin_kernel_iokit::{LifetimeMutex, Operations, ScanoutStorage};
use pectin_platform_mailbox_channel::Channel as Mailbox;

pub(crate) mod transaction;

#[repr(C)]
pub struct Device {
    engine: *mut Engine,
    apertures: &'static Apertures,
    mutex: &'static LifetimeMutex,
    mailbox: extern "C" fn() -> &'static Mailbox,
}

impl Device {
    // Never construct an engine reference until the shared lock is held.
    // Keep the guard on this thread across validation and all callbacks.
    fn locked<T>(&self, operation: impl FnOnce(Option<&mut Engine>) -> T) -> T {
        // SAFETY: The native table and shared audio/display lock slot have
        // boot lifetime. Callers run on ordinary threads without recursion.
        let guard = unsafe { self.mutex.acquire() };
        let engine = guard.as_ref().map(|_| {
            // SAFETY: The native adapter retains one initialized engine.
            // Only the lock owner may borrow it after serialized boot.
            unsafe { &mut *self.engine }
        });
        operation(engine)
    }
}

// The callback lends the same boot-owned words and register-independent
// log sink as drivers/audio/hdmi_audio_bcm2712.cpp. Never borrow the entire
// boot sink, which can be updated independently during reconnection.
#[repr(C)]
struct Invalidation {
    state: *mut u32,
    port: *const u32,
    log: unsafe extern "C" fn(bool, *const c_char, u32),
}

#[repr(C)]
pub struct Notification {
    audio: *const Invalidation,
    storage: *const ScanoutStorage,
    operations: *const Operations,
    clear_bytes: *const u32,
}

const _: () = {
    assert!(size_of::<Invalidation>() == 24 && align_of::<Invalidation>() == 8);
    assert!(offset_of!(Invalidation, state) == 0 && offset_of!(Invalidation, port) == 8);
    assert!(offset_of!(Invalidation, log) == 16);
    assert!(size_of::<Notification>() == 32 && align_of::<Notification>() == 8);
    assert!(offset_of!(Notification, audio) == 0 && offset_of!(Notification, storage) == 8);
    assert!(
        offset_of!(Notification, operations) == 16 && offset_of!(Notification, clear_bytes) == 24
    );
};

impl Notification {
    // SAFETY: The accepted native request keeps all non-null fields live
    // and holds the HDMI lock. The per-display owner excludes changes to
    // the storage record and byte count until the mode change returns.
    unsafe fn apply(&self) {
        // SAFETY: The primary lends a boot-lifetime record. The secondary
        // and boot modes supply null and do not change the audio generation.
        if let Some(audio) = unsafe { self.audio.as_ref() } {
            // SAFETY: The audio generation has aligned, atomic access only.
            let state = unsafe { AtomicU32::from_ptr(audio.state) };
            pectin_driver_audio::generation::invalidate(
                state,
                // SAFETY: Audio publishes this immutable port before readiness.
                || unsafe { audio.port.read() },
                // SAFETY: Both log sinks accept this static, NUL-terminated
                // format and exactly one 32-bit port. Neither retains it.
                |uart, format, port| unsafe { (audio.log)(uart, format.as_ptr(), port) },
            );
        }
        // The original notification reads the clear count after audio logging.
        // SAFETY: The mode owner supplies its own stable count or no operation.
        let Some(&bytes) = (unsafe { self.clear_bytes.as_ref() }) else {
            return;
        };
        if bytes != 0 {
            // SAFETY: A nonzero count has a pinned framebuffer and live IOKit
            // operations. The mode owner excludes other CPU writes. As before,
            // the previous display list may still read this storage.
            unsafe { (*self.storage).clear_frame(&*self.operations, bytes as usize) };
        }
    }
}

#[repr(C)]
pub struct Window {
    region: *mut c_void,
    base: u64,
    bytes: u32,
}

#[repr(C)]
pub struct Apertures {
    shared: [Window; 3],
    ports: [[Window; 7]; 2],
    valid: unsafe extern "C" fn(*const c_void) -> bool,
    map: unsafe extern "C" fn(*mut c_void, &IoPages, u32) -> bool,
    chip_id: unsafe extern "C" fn() -> u32,
    parse: unsafe extern "C" fn(*const c_char, *mut c_void, i32) -> i32,
}

impl Session for Apertures {
    fn enabled(&self) -> bool {
        crate::link::prepare::enabled(|key, value, size| {
            // SAFETY: The boot parser receives a terminated key and a writable
            // word of exactly the advertised size. It retains neither pointer.
            unsafe { (self.parse)(key.as_ptr(), core::ptr::from_mut(value).cast(), size) }
        })
    }
}

impl Mapper for Apertures {
    type Window = Window;

    fn shared(&self) -> &[Window; 3] {
        &self.shared
    }

    fn ports(&self) -> &[[Window; 7]; 2] {
        &self.ports
    }

    fn valid(&self, window: &Window) -> bool {
        // SAFETY: The native adapter retains each mapping object for boot.
        unsafe { (self.valid)(window.region) }
    }

    fn map(&self, window: &Window) -> bool {
        let pages = IoPages::covering(window.base, window.bytes as usize, 16383);
        // SAFETY: The lock protects the empty mapping. Each checked physical
        // interval belongs to the corresponding native register bank.
        unsafe { (self.map)(window.region, &pages, window.bytes) }
    }

    fn chip_id(&self) -> u32 {
        // SAFETY: The caller just validated HVS before reading register zero.
        unsafe { (self.chip_id)() }
    }
}

#[repr(C)]
pub struct Phy {
    phy: *const c_void,
    rate: *const c_void,
    hdmi: *const c_void,
    dvp: *const c_void,
    valve: *const c_void,
    csc: *const c_void,
    video: *const c_void,
    packet: *const c_void,
    hvs: *const c_void,
    controller: *const c_void,
    valid: unsafe extern "C" fn(*const c_void) -> bool,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
    read: unsafe extern "C" fn(*const c_void, u32, &mut u32) -> bool,
    delay_us: extern "C" fn(u32),
    sleep_ms: extern "C" fn(u32),
    unconfirmed_hdr: extern "C" fn(u32),
    dsb_sy: extern "C" fn(),
    ddc_base: u64,
    ddc: *mut c_void,
    map_ddc: unsafe extern "C" fn(u32, &IoPages, *mut c_void) -> bool,
    now_usec: extern "C" fn() -> u64,
    report: unsafe extern "C" fn(u32, &Timing, u8, &ModeSetResult, bool, bool),
}

const _: () = {
    assert!(link::Rate::Invalid as u32 == 0 && link::Rate::Ordinary as u32 == 1);
    assert!(link::Rate::High as u32 == 2);
    assert!(size_of::<Window>() == 24 && align_of::<Window>() == 8);
    assert!(
        offset_of!(Window, region) == 0
            && offset_of!(Window, base) == 8
            && offset_of!(Window, bytes) == 16
    );
    assert!(size_of::<Apertures>() == 440 && align_of::<Apertures>() == 8);
    assert!(offset_of!(Apertures, shared) == 0 && offset_of!(Apertures, ports) == 72);
    assert!(offset_of!(Apertures, valid) == 408 && offset_of!(Apertures, map) == 416);
    assert!(offset_of!(Apertures, chip_id) == 424 && offset_of!(Apertures, parse) == 432);
    assert!(size_of::<Device>() == 32 && align_of::<Device>() == 8);
    assert!(offset_of!(Device, engine) == 0 && offset_of!(Device, apertures) == 8);
    assert!(offset_of!(Device, mutex) == 16 && offset_of!(Device, mailbox) == 24);
    assert!(offset_of!(Engine, ready) == 18);
    assert!(size_of::<Phy>() == 176 && align_of::<Phy>() == 8);
    assert!(offset_of!(Phy, phy) == 0 && offset_of!(Phy, rate) == 8);
    assert!(offset_of!(Phy, hdmi) == 16 && offset_of!(Phy, dvp) == 24);
    assert!(offset_of!(Phy, valve) == 32 && offset_of!(Phy, csc) == 40);
    assert!(offset_of!(Phy, video) == 48 && offset_of!(Phy, packet) == 56);
    assert!(offset_of!(Phy, hvs) == 64 && offset_of!(Phy, controller) == 72);
    assert!(offset_of!(Phy, valid) == 80);
    assert!(offset_of!(Phy, write) == 88 && offset_of!(Phy, read) == 96);
    assert!(offset_of!(Phy, delay_us) == 104 && offset_of!(Phy, sleep_ms) == 112);
    assert!(offset_of!(Phy, unconfirmed_hdr) == 120 && offset_of!(Phy, dsb_sy) == 128);
    assert!(offset_of!(Phy, ddc_base) == 136 && offset_of!(Phy, ddc) == 144);
    assert!(offset_of!(Phy, map_ddc) == 152 && offset_of!(Phy, now_usec) == 160);
    assert!(size_of::<Setup>() == 1 && align_of::<Setup>() == 1);
    assert!(size_of::<ModeSetResult>() == 52 && align_of::<ModeSetResult>() == 4);
    assert!(offset_of!(ModeSetResult, ok) == 0 && offset_of!(ModeSetResult, hvs_d0) == 1);
    assert!(offset_of!(ModeSetResult, waits) == 2 && offset_of!(ModeSetResult, vco_div) == 4);
    assert!(offset_of!(ModeSetResult, rm_offset) == 8 && offset_of!(ModeSetResult, pclk_hz) == 12);
    assert!(
        offset_of!(ModeSetResult, hvs_ctrl0) == 16 && offset_of!(ModeSetResult, hvs_primary) == 20
    );
    assert!(size_of::<Waits>() == 2 && align_of::<Waits>() == 1);
    assert!(offset_of!(Waits, checked) == 0 && offset_of!(Waits, expired) == 1);
    assert!(offset_of!(Phy, report) == 168);
    assert!(size_of::<Port>() == 8 && align_of::<Port>() == 4);
    assert!(
        offset_of!(Port, rate) == 0
            && offset_of!(Port, sink) == 4
            && offset_of!(Port, firmware) == 7
    );
    assert!(size_of::<Engine>() == 20 && align_of::<Engine>() == 4);
    assert!(
        offset_of!(Engine, ports) == 0
            && offset_of!(Engine, setup) == 16
            && offset_of!(Engine, chip) == 17
    );
    assert!(size_of::<Target>() == 56 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, timing) == 0 && offset_of!(Target, address) == 32);
    assert!(offset_of!(Target, stride) == 40 && offset_of!(Target, slot) == 44);
    assert!(offset_of!(Target, hdmi) == 48 && offset_of!(Target, scdc) == 49);
    assert!(size_of::<Values>() == 176 && align_of::<Values>() == 8);
    assert!(offset_of!(Values, image) == 0 && offset_of!(Values, frame) == 36);
    assert!(offset_of!(Values, plan) == 72 && offset_of!(Values, plane) == 120);
    assert!(offset_of!(Values, slot) == 164 && offset_of!(Values, high) == 168);
    assert!(size_of::<State>() == 3 && align_of::<State>() == 1);
    assert!(offset_of!(State, clear) == 1 && offset_of!(State, completed) == 2);
    assert!(size_of::<Raster>() == 36 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, y2alt) == 16 && offset_of!(Raster, counts) == 20);
    assert!(size_of::<AviImage>() == 36 && align_of::<AviImage>() == 4);
    assert!(size_of::<Plan>() == 48 && align_of::<Plan>() == 8);
    assert!(offset_of!(Plan, divider) == 8 && offset_of!(Plan, nominal) == 16);
    assert!(offset_of!(Plan, count) == 24 && offset_of!(Plan, divider_word) == 28);
    assert!(
        offset_of!(Plan, count_word) == 32
            && offset_of!(Plan, word_mode) == 36
            && offset_of!(Plan, profile) == 40
    );
    assert!(size_of::<Channel>() == 24 && align_of::<Channel>() == 4);
    assert!(offset_of!(Channel, head) == 8 && offset_of!(Channel, active) == 20);
    assert!(
        size_of::<Plane>() == 44 && align_of::<Plane>() == 4 && offset_of!(Plane, control) == 40
    );
    assert!(size_of::<Rates>() == 12 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, second) == 4 && offset_of!(Rates, third) == 8);
};

impl phy::Bus for Phy {
    fn write_phy(&self, offset: u32, value: u32) {
        // SAFETY: The locked transmitter owns the mapped PHY. The fixed
        // program checks every aligned offset against the aperture at build time.
        unsafe { (self.write)(self.phy, offset, value) }
    }

    fn write_rate(&self, offset: u32, value: u32) {
        // SAFETY: Only startup writes the checked rate-manager word.
        unsafe { (self.write)(self.rate, offset, value) }
    }

    fn read_phy(&self, offset: u32) -> Option<u32> {
        let mut word = 0;
        // SAFETY: The adapter checks mapping validity before the pulse read
        // and writes only this local word before returning synchronously.
        unsafe { (self.read)(self.phy, offset, &mut word) }.then_some(word)
    }

    fn delay_us(&self, us: u32) {
        (self.delay_us)(us)
    }

    fn sleep_ms(&self, ms: u32) {
        (self.sleep_ms)(ms)
    }
}

struct Region<'a, const BYTES: u32> {
    io: &'a Phy,
    bank: *const c_void,
}

impl<const BYTES: u32> pipeline::Region for Region<'_, BYTES> {
    const BYTES: u32 = BYTES;

    fn valid(&self) -> bool {
        // SAFETY: The mapping object is borrowed throughout the locked call.
        unsafe { (self.io.valid)(self.bank) }
    }

    fn read(&self, offset: u32) -> Option<u32> {
        if !offset.is_multiple_of(4) || offset >= BYTES {
            return None;
        }
        let mut word = 0;
        // SAFETY: Each aperture spans BYTES whole, aligned bytes in multiples
        // of four. The adapter checks validity before reading one register.
        unsafe { (self.io.read)(self.bank, offset, &mut word) }.then_some(word)
    }

    fn write(&self, offset: u32, value: u32) {
        if offset.is_multiple_of(4) && offset < BYTES {
            // SAFETY: The mode setter owns this live, word-aligned window
            // exclusively. Stores follow the stage's validity check.
            unsafe { (self.io.write)(self.bank, offset, value) }
        }
    }
}

// The native adapter copies the controller into private scratch on each
// successful map. No Rust reference ever borrows the shared EDID cache.
struct Ddc<'a>(&'a Phy);

impl ddc::Bus for Ddc<'_> {
    fn read(&self, offset: u32) -> u32 {
        let mut word = 0;
        // SAFETY: Only DDC control and status are read here. Both are aligned
        // words inside the current, live 0x58-byte window.
        unsafe { (self.0.read)(self.0.ddc, offset, &mut word) };
        word
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The SCDC write program uses only aligned register offsets
        // from 0 through 0x50, within the same controller snapshot.
        unsafe { (self.0.write)(self.0.ddc, offset, value) }
    }

    fn now(&self) -> u64 {
        (self.0.now_usec)()
    }

    fn delay(&self, us: u32) {
        (self.0.delay_us)(us)
    }
}

impl completion::Bus for Phy {
    fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool {
        ddc::scdc(&Ddc(self), self.ddc_base, offset, value, |pages| {
            // SAFETY: Each attempt borrows the port's private controller
            // snapshot before the first DDC access under the HDMI lock.
            unsafe { (self.map_ddc)(port, pages, self.ddc) }
        })
    }

    fn hdmi(&self) -> impl pipeline::Region {
        Region::<0x300> {
            io: self,
            bank: self.hdmi,
        }
    }

    fn dvp(&self) -> impl pipeline::Region {
        Region::<0x200> {
            io: self,
            bank: self.dvp,
        }
    }

    fn valve(&self) -> impl pipeline::Region {
        Region::<0x100> {
            io: self,
            bank: self.valve,
        }
    }

    fn csc(&self) -> impl pipeline::Region {
        Region::<0x80> {
            io: self,
            bank: self.csc,
        }
    }

    fn video(&self) -> impl pipeline::Region {
        Region::<0x100> {
            io: self,
            bank: self.video,
        }
    }

    fn hvs(&self) -> impl pipeline::Region {
        Region::<0x1a000> {
            io: self,
            bank: self.hvs,
        }
    }

    fn controller(&self) -> impl pipeline::Region {
        Region::<0x10> {
            io: self,
            bank: self.controller,
        }
    }

    fn dsb_sy(&self) {
        (self.dsb_sy)()
    }

    fn packet(&self) -> impl pipeline::Region {
        Region::<0x200> {
            io: self,
            bank: self.packet,
        }
    }

    fn separate_packet_bank(&self) -> bool {
        self.hdmi != self.packet
    }

    fn unconfirmed_hdr(&self, port: u32) {
        (self.unconfirmed_hdr)(port)
    }

    fn report(
        &self,
        port: u32,
        timing: &Timing,
        chip: u8,
        out: &ModeSetResult,
        high: bool,
        acknowledged: bool,
    ) {
        // SAFETY: The native logger reads these initialized snapshots
        // synchronously and retains neither pointer.
        unsafe { (self.report)(port, timing, chip, out, high, acknowledged) }
    }
}

/// # Safety
/// Supply the boot-owned mode setter and call from an ordinary thread
/// outside the shared HDMI lock. No callback may reenter modesetting.
// SAFETY: The native caller lends an immutable device with synchronized state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_supported(device: &Device) -> bool {
    device.locked(|engine| {
        engine
            .is_some_and(|engine| device.apertures.enabled() && engine.supported(device.apertures))
    })
}

/// # Safety
/// Use the same boot-owned device and lock contract as the support query.
// SAFETY: The native monitor calls this outside the HDMI lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_detached(device: &Device, port: u32) {
    device.locked(|engine| {
        if let Some(port) = engine.and_then(|engine| engine.ports.get_mut(port as usize)) {
            port.sink = State::default();
        }
    });
}

/// # Safety
/// Lend the boot-owned device and the selected port's register interface,
/// including exclusive DDC scratch, outside the HDMI lock. Supply disjoint
/// writable storage for the optional admission flag.
// SAFETY: The display owner keeps the selected mappings live through shutdown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_stop(
    device: &Device,
    port: u32,
    io: Option<&Phy>,
    began: Option<&mut MaybeUninit<bool>>,
) -> bool {
    device.locked(|mut engine| {
        let admitted = engine.as_mut().is_some_and(|engine| {
            device.apertures.enabled() && engine.request(device.apertures, port)
        });
        if let Some(began) = began {
            began.write(admitted);
        }
        let (Some(engine), Some(io)) = (engine, io) else {
            return false;
        };
        admitted && engine.ready.get(port as usize) == Some(&true) && engine.stop(io, port)
    })
}

/// # Safety
/// Lend the boot-owned device outside its lock. Each request must lend a
/// readable timing through validation, a private initialized target, its
/// own register interface and DDC scratch, and a disjoint writable result.
/// The inactive lists must be disjoint from each other and all live lists.
/// A single-port notification may reuse the timing. It must supply the
/// native owners' records for Notification::apply. No callback may unwind,
/// retain a request or reenter the driver.
// SAFETY: The display owner holds its outer mode admission throughout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_program(
    device: &Device,
    primary: u32,
    first: &mut transaction::Request<'_, Phy>,
    second: Option<&mut transaction::Request<'_, Phy>>,
    notify: Option<unsafe extern "C" fn() -> Notification>,
) -> bool {
    device.locked(|engine| {
        let mailbox = (device.mailbox)();
        transaction::program(
            engine,
            device.apertures,
            mailbox,
            primary,
            first,
            second,
            || {
                if let Some(notify) = notify {
                    // SAFETY: The callback runs once after timing validation
                    // under the lock. Its records stay live through the change.
                    unsafe { notify().apply() };
                }
            },
        )
    })
}

// SAFETY: receiver_gate.hpp supplies a decoded clock and SCDC flag by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_permits(hz: u32, limit_millions: u32, scdc: bool) -> bool {
    link::permits(hz, limit_millions, scdc)
}

/// # Safety
/// Supply exclusive writable storage for one Channel for this call.
// SAFETY: hvs_layout.hpp supplies a local output and passes scalar indices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_channel(
    later: bool,
    index: u32,
    out: &mut MaybeUninit<Channel>,
) {
    out.write(link::channel(later, index));
}
