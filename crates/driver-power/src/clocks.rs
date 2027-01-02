//! ARM and V3D transactions and the thermal watchdog from vc_mailbox.cpp at be8add84.
#![allow(
    unsafe_code,
    reason = "XNU clock startup, watchdog MMIO and native telemetry outputs"
)]

mod governor;

use crate::cpu_report;
use core::ffi::{CStr, c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{
    AtomicBool, AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};
use pectin_kernel_iokit::{Mapping, delay_us, log_words};
use pectin_platform_mailbox::{Range, Rates, Telemetry, channel, probe, transition};
use pectin_platform_mailbox_channel::{Clocks, readings, temperature};

type Object = *mut c_void;

// SAFETY: XNU 26B131 declarations in kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_PE_parse_boot_argn(name: *const c_char, value: Object, bytes: i32) -> i32;
    fn kpi_IOCreateThread(entry: unsafe extern "C" fn(Object), arg: Object) -> Object;
    fn kpi_IOSleep(millis: u32);
    fn kpi_ml_io_map(start: u64, length: u64) -> usize;
}

const MHZ: u32 = 1_000_000;
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static ARM_LOW: AtomicU32 = AtomicU32::new(0);
static ARM_HIGH: AtomicU32 = AtomicU32::new(0);
static V3D_LOW: AtomicU32 = AtomicU32::new(0);
static V3D_HIGH: AtomicU32 = AtomicU32::new(0);
static ARM_REQUEST: AtomicU32 = AtomicU32::new(0);
static V3D_REQUEST: AtomicU32 = AtomicU32::new(0);
static CEILING: AtomicU32 = AtomicU32::new(0);
static GOVERNED: AtomicBool = AtomicBool::new(false);
static AVS_PUBLISHED: AtomicBool = AtomicBool::new(false);
static mut AVS: Mapping = Mapping::EMPTY;

fn arm_range() -> Range {
    Range {
        low: ARM_LOW.load(Relaxed),
        high: ARM_HIGH.load(Relaxed),
    }
}

fn v3d_range() -> Range {
    Range {
        low: V3D_LOW.load(Relaxed),
        high: V3D_HIGH.load(Relaxed),
    }
}

fn parse(key: &CStr, value: &mut u32) -> bool {
    // SAFETY: The parser reads a terminated key and writes at most one word.
    unsafe { kpi_PE_parse_boot_argn(key.as_ptr(), ptr::from_mut(value).cast(), 4) != 0 }
}

fn argument(key: &CStr, default: u32) -> u32 {
    let mut value = default;
    parse(key, &mut value);
    value
}

fn sleep(ms: u32) {
    // SAFETY: Called only on a sleepable worker thread without the mailbox lock.
    unsafe { kpi_IOSleep(ms) }
}

fn hot() -> bool {
    channel().thermal_throttled().load(Acquire)
}

// Both requests belong to one transaction. Only read or replace them under
// the channel lock. The firmware ranges never change after the startup probe.
fn requested(_: &Clocks<'_>) -> Rates {
    Rates {
        arm: ARM_REQUEST.load(Relaxed),
        v3d: V3D_REQUEST.load(Relaxed),
    }
}

fn configure(clocks: &Clocks<'_>, mhz: Rates, boot: bool) {
    let current = if boot {
        Rates { arm: 0, v3d: 0 }
    } else {
        requested(clocks)
    };
    let rates = current.requested(arm_range(), v3d_range(), mhz, boot);
    ARM_REQUEST.store(rates.arm, Relaxed);
    V3D_REQUEST.store(rates.v3d, Relaxed);
}

fn limits(clocks: &Clocks<'_>, hot: bool) -> Rates {
    requested(clocks).writes(hot, false, true, true)
}

fn arm_clock(clocks: &Clocks<'_>, hz: u32) -> u32 {
    let Some(actual) = clocks.arm(hz) else {
        return 0;
    };
    if hz != 0 {
        cpu_report::acknowledged(actual);
    }
    actual
}

fn apply(clocks: &Clocks<'_>, arm: bool, v3d: bool, read_back: bool) -> Rates {
    let hot = hot();
    let governed = GOVERNED.load(Acquire);
    let rates = requested(clocks).writes(hot, governed, arm, v3d);
    CEILING.store(limits(clocks, hot).arm, Release);
    let mut actual = Rates { arm: 0, v3d: 0 };
    if rates.arm != 0 || read_back {
        actual.arm = arm_clock(clocks, rates.arm);
    }
    if rates.v3d != 0 || read_back {
        actual.v3d = clocks.v3d(rates.v3d).unwrap_or_default();
    }
    actual
}

/// # Safety
/// Fan startup runs after the only attempt to initialize the clock service.
/// If that attempt failed, the initial empty mapping must remain unchanged.
pub unsafe fn avs_mapping() -> &'static Mapping {
    let avs = &raw const AVS;
    // SAFETY: Caller excludes all further writes for the boot lifetime.
    unsafe { &*avs }
}

fn avs_sample() -> u32 {
    if !AVS_PUBLISHED.load(Acquire) {
        return 0;
    }
    // SAFETY: The aligned monitor register fits in the permanent 0x300-byte
    // bank. Only a successful map publishes this bank to the watchdog.
    unsafe { avs_mapping().read32(0x200) }
}

pub fn soc_temperature() -> Option<u32> {
    temperature(avs_sample(), |words| channel().send(words))
}

const PASSWORD: u32 = 0x5a00_0000;
const WATCHDOG: usize = 0x24;
const RESET: usize = 0x1c;

fn arm_watchdog(bank: &mut Mapping) -> u32 {
    let mut seconds = 0;
    if !parse(c"pi5_hw_wdt", &mut seconds) || seconds == 0 {
        return 0;
    }
    seconds = if seconds == 1 {
        15
    } else {
        seconds.clamp(5, 15)
    };
    // SAFETY: The page plan covers BCM2712's PM registers for this thread.
    let map = |start, len| unsafe { kpi_ml_io_map(start, len) };
    if !bank.map(0x0010_7d20_0000, 0x1000, map) {
        return 0;
    }
    let word = PASSWORD | (seconds << 16);
    // SAFETY: Both aligned words lie inside the mapped window. Only this
    // thread pets the watchdog. Preserve unrelated reset-control bits.
    unsafe {
        bank.write32(WATCHDOG, word);
        let reset = PASSWORD | (bank.read32(RESET) & 0xffff_ffcf) | 0x20;
        bank.write32(RESET, reset);
        log_words(
            c"[pectin:wdt] BCM2712 hardware watchdog armed (timeout=%us, pet=5s)\n",
            &[seconds.into()],
        );
    }
    word
}

unsafe extern "C" fn watchdog(_: Object) {
    let mut bank = Mapping::EMPTY;
    let word = arm_watchdog(&mut bank);
    let thermal = channel().thermal_throttled();
    loop {
        sleep(5000);
        if bank.valid() {
            // SAFETY: Only a successful arm mapped this permanent PM window.
            unsafe { bank.write32(WATCHDOG, word) }
        }
        let Some((temp, hot)) = transition(avs_sample(), thermal, |w| channel().send(w)) else {
            continue;
        };
        let cap = channel().with_clocks(|clocks| {
            thermal.store(hot, Release);
            let cap = limits(clocks, hot);
            apply(clocks, true, true, false);
            cap
        });
        if let Some(cap) = cap {
            // SAFETY: Three unsigned words, after releasing the mailbox lock.
            unsafe {
                log_words(
                    c"[pectin:thermal] %u mC, ARM/V3D limits %u/%u MHz\n",
                    &[temp.into(), (cap.arm / MHZ).into(), (cap.v3d / MHZ).into()],
                );
            }
        }
    }
}

/// # Safety
/// Run only on the serial board discovery thread. It owns the revision
/// cache and timer mappings until publication. Supply this XNU release's
/// validated IOService size and CPU report slots.
pub unsafe fn start_clocks(slots: &[u32; 3]) -> bool {
    if INITIALIZED.load(Relaxed) {
        return true;
    }
    let channel = channel();
    // SAFETY: The only boot thread prepares the permanent channel.
    if !unsafe { channel.prepare() } {
        return false;
    }
    let (mut arm, mut v3d, mut core_max) = (arm_range(), v3d_range(), 0);
    // SAFETY: Only discovery writes this word. Readers start after the
    // startup probe. Earlier key acquisition has released its borrow.
    let revision = unsafe { &mut *channel.revision_slot() };
    let info = probe(channel, revision, &mut arm, &mut v3d, &mut core_max);
    ARM_LOW.store(arm.low, Relaxed);
    ARM_HIGH.store(arm.high, Relaxed);
    V3D_LOW.store(v3d.low, Relaxed);
    V3D_HIGH.store(v3d.high, Relaxed);
    // SAFETY: Both diagnostics take only unsigned Darwin argument words.
    unsafe {
        log_words(
            c"[pectin:mailbox] BCM2712 rev=0x%x temp=%u.%u C (max=%u.%u C) throttled=0x%x\n",
            &[
                (*revision).into(),
                (info.temperature / 1000).into(),
                (info.temperature % 1000 / 100).into(),
                (info.maximum / 1000).into(),
                (info.maximum % 1000 / 100).into(),
                info.throttled.into(),
            ],
        );
        log_words(c"[pectin:mailbox] CLOCKS ARM=%u/%u MHz (meas=%u) V3D=%u/%u MHz CORE=%u/%u MHz EMMC2=%u MHz\n",
            &[(info.arm/MHZ).into(),(arm.high/MHZ).into(),(info.measured/MHZ).into(),
              (info.v3d/MHZ).into(), (v3d.high/MHZ).into(), (info.core/MHZ).into(),
              (core_max/MHZ).into(), (info.emmc/MHZ).into()]);
    }

    let targets = Rates {
        arm: argument(c"pi5_arm_mhz", 0),
        v3d: argument(c"pi5_v3d_mhz", 0),
    };
    let Some(boot) = channel.with_clocks(|clocks| {
        configure(clocks, targets, true);
        apply(clocks, true, true, false)
    }) else {
        return false;
    };
    delay_us(2000);
    // SAFETY: Boot retains both callbacks, all mappings and the XNU slots.
    // The watchdog is started before AVS setup just as in the native driver.
    unsafe {
        log_words(
            c"[pectin:clock] firmware acknowledged ARM/V3D %u/%u MHz\n",
            &[(boot.arm / MHZ).into(), (boot.v3d / MHZ).into()],
        );
        log_words(
            c"[pectin:mailbox] Starting thermal watchdog thread...\n",
            &[],
        );
        kpi_IOCreateThread(watchdog, ptr::null_mut());
        INITIALIZED.store(true, Relaxed);
        let avs = &raw mut AVS;
        if (*avs).map(0x0010_7d54_2000, 0x300, |start, len| {
            kpi_ml_io_map(start, len)
        }) {
            AVS_PUBLISHED.store(true, Release);
        }
        channel.enable_interrupts();
        governor::start(slots, arm);
        log_words(c"[pectin:mailbox] Mailbox ready!\n", &[]);
    }
    true
}

// SAFETY: GPU recovery restores only the current V3D request.
#[unsafe(no_mangle)]
extern "C" fn pectin_restore_v3d_clock() -> u32 {
    channel()
        .with_clocks(|c| apply(c, false, true, false).v3d)
        .unwrap_or_default()
}

// SAFETY: The GPU service supplies optional writable words. As in the
// original API, write ARM first even when both pointers alias.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_set_target_clocks(
    arm: u32,
    v3d: u32,
    out_arm: *mut u32,
    out_v3d: *mut u32,
) {
    let actual = channel()
        .with_clocks(|c| {
            configure(c, Rates { arm, v3d }, false);
            apply(c, arm != 0, v3d != 0, true)
        })
        .unwrap_or(Rates { arm: 0, v3d: 0 });
    // SAFETY: Both optional outputs are valid until return and no
    // references are formed across the independent writes.
    unsafe {
        if !out_arm.is_null() {
            out_arm.write(actual.arm / MHZ);
        }
        if !out_v3d.is_null() {
            out_v3d.write(actual.v3d / MHZ);
        }
    }
}

// SAFETY: AppleSMC lends one writable word or null for the synchronous result.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_soc_temperature(out: Option<&mut MaybeUninit<u32>>) -> bool {
    let Some(temp) = soc_temperature() else {
        return false;
    };
    if let Some(out) = out {
        out.write(temp);
    }
    true
}

// SAFETY: Native callers lend one exclusive Telemetry record whose size
// and field offsets are checked in both interface definitions.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_query_telemetry(out: &mut MaybeUninit<Telemetry>) {
    let channel = channel();
    let ready = channel.ready();
    let revision = channel.revision();
    let arm_max = ARM_HIGH.load(Relaxed);
    let v3d_max = V3D_HIGH.load(Relaxed);
    let live = readings(|words| channel.send(words), ready);
    out.write(Telemetry {
        revision,
        arm: live.arm,
        arm_measured: live.arm_measured,
        arm_max,
        v3d: live.v3d,
        v3d_measured: live.v3d_measured,
        v3d_max,
        temperature: live.temperature,
        throttled: live.throttled,
    });
}
