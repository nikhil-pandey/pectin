//! RP1 fan service from drivers/sensors/fan_rp1.cpp at 50e0de94.
#![allow(
    unsafe_code,
    reason = "Boot lifetime, XNU lock and worker, RP1 mappings and registry calls"
)]

use crate::fan::{
    Board, Config, Controller, PollState, Program, Property, Report, RequestResult, Telemetry, rp1,
};
use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_driver_gpu::report::{Reporter, Sources};
use pectin_kernel_io_pages::IoPages;
use pectin_kernel_iokit::Mapping;
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply, temperature};

// SAFETY: kernel/runtime/darwin_abi.hpp declares these exact XNU signatures.
unsafe extern "C" {
    fn kpi_IOCreateThread(
        entry: unsafe extern "C" fn(*mut c_void),
        arg: *mut c_void,
    ) -> *mut c_void;
    fn kpi_IOSleep(ms: u32);
    fn kpi_IOLockAlloc() -> *mut c_void;
    fn kpi_IOLockLock(lock: *mut c_void);
    fn kpi_IOLockUnlock(lock: *mut c_void);
    fn kpi_IOService_getPlatform() -> *mut c_void;
    fn kpi_IORegistryEntry_setPropBool(entry: *mut c_void, key: *const c_char, value: bool)
    -> bool;
    fn kpi_IORegistryEntry_setPropStr(
        entry: *mut c_void,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropU64(
        entry: *mut c_void,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
    fn kpi_PE_parse_boot_argn(key: *const c_char, out: *mut c_void, bytes: i32) -> i32;
    fn kpi_kauth_getuid() -> u32;
    fn kpi_ml_io_map(start: u64, length: u64) -> usize;
}

#[derive(Default)]
struct Banks([Mapping; 5]);

impl rp1::Registers for Banks {
    fn map(&mut self, bank: rp1::Bank, pages: &IoPages, bytes: u32) -> bool {
        if pages.length == 0 {
            return false;
        }
        // SAFETY: Board::connect and probe select only RP1 device windows at
        // the enumerated BAR. The kernel retains successful mappings for boot.
        let address = unsafe { kpi_ml_io_map(pages.start, pages.length) };
        self.0[bank as usize].install(address, pages.displacement, bytes as usize)
    }

    fn read(&self, register: rp1::Register) -> u32 {
        let (bank, offset) = register.address();
        // SAFETY: Only rp1 constructs registers. It checks mapping success
        // before reading aligned words. Polling reads TACH only after probe.
        unsafe { self.0[bank as usize].read32(offset) }
    }

    fn write(&self, register: rp1::Register, value: u32) {
        let (bank, offset) = register.address();
        // SAFETY: Startup or the locked worker owns this mapped bank. The
        // largest RIO alias is 0x3000 in its 0x4000-byte window.
        unsafe { self.0[bank as usize].write32(offset, value) };
    }

    fn delay(&self, us: u32) {
        if us == 0 {
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            let (mut hz, start): (u64, u64);
            // SAFETY: Same EL1 generic timer registers and synchronization as
            // udelay in vma2_kpi.hpp. These reads have no memory operands.
            unsafe {
                core::arch::asm!("mrs {}, cntfrq_el0", out(reg) hz, options(nostack, preserves_flags));
                if hz == 0 {
                    hz = 54_000_000;
                }
                core::arch::asm!("isb", "mrs {}, cntvct_el0", out(reg) start, options(nostack, preserves_flags));
            }
            let ticks = u64::from(us).wrapping_mul(hz).wrapping_add(999_999) / 1_000_000;
            loop {
                let now: u64;
                // SAFETY: EL1 retains access to the same virtual counter.
                unsafe {
                    core::arch::asm!("mrs {}, cntvct_el0", out(reg) now, options(nostack, preserves_flags));
                }
                if now.wrapping_sub(start) >= ticks {
                    break;
                }
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        unreachable!("RP1 fan startup requires the ARM generic timer");
    }
}

struct Platform(*mut c_void);

impl Platform {
    fn current() -> Option<Self> {
        // SAFETY: XNU retains the platform service for the system lifetime.
        let entry = unsafe { kpi_IOService_getPlatform() };
        (!entry.is_null()).then_some(Self(entry))
    }

    fn set(&self, key: &'static CStr, property: Property) {
        let key = key.as_ptr();
        // SAFETY: The entry is live. All strings have static storage and
        // the native setters synchronously copy the corresponding values.
        unsafe {
            match property {
                Property::Flag(value) => kpi_IORegistryEntry_setPropBool(self.0, key, value),
                Property::Text(value) => {
                    kpi_IORegistryEntry_setPropStr(self.0, key, value.as_ptr())
                }
                Property::Number(value, bits) => {
                    kpi_IORegistryEntry_setPropU64(self.0, key, value.into(), bits)
                }
            };
        }
    }
}

fn publish(snapshot: &Report) {
    if let Some(platform) = Platform::current() {
        snapshot.publish(|key, value| platform.set(key, value));
    }
}

struct State {
    control: Controller,
    polling: PollState,
}

struct Fan {
    config: &'static Config,
    mailbox: &'static Channel,
    avs: &'static Mapping,
    io: Banks,
    program: Program,
    lock: *mut c_void,
    state: UnsafeCell<State>,
}

// One startup writer. Publish only after launch or the full-cooling recovery.
// A root search without board discovery can still start the SMC service.
static mut STORAGE: MaybeUninit<Fan> = MaybeUninit::uninit();
static SERVICE: AtomicPtr<Fan> = AtomicPtr::new(ptr::null_mut());

fn service() -> Option<&'static Fan> {
    // SAFETY: Only pectin_fan_init publishes a fully initialized, permanent
    // instance. All subsequent writes are to State under its IOLock.
    unsafe { SERVICE.load(Ordering::Acquire).as_ref() }
}

impl Fan {
    fn locked<T>(&self, update: impl FnOnce(&mut State) -> T) -> Option<T> {
        if self.lock.is_null() {
            return None;
        }
        // SAFETY: This boot-owned IOLock serializes every worker and client
        // access. No reference escapes the update, which cannot unwind in XNU.
        unsafe {
            kpi_IOLockLock(self.lock);
            let result = update(&mut *self.state.get());
            kpi_IOLockUnlock(self.lock);
            Some(result)
        }
    }

    fn poll(&self, initial: bool) -> bool {
        let avs = if self.avs.valid() {
            // SAFETY: The mailbox retains the 0x300-byte AVS TMON window.
            // Its aligned sample word is shared read-only with the watchdog.
            unsafe { self.avs.read32(0x200) }
        } else {
            0
        };
        let sample = temperature(avs, |words| {
            matches!(self.mailbox.exchange(words), Reply::Received)
        });
        let mut snapshot = Report::default();
        let Some(stats) = self.locked(|state| {
            let stats = state.polling.poll(
                &mut state.control,
                self.config,
                &self.program,
                &self.io,
                sample,
                initial,
            );
            state.control.snapshot(&mut snapshot);
            stats
        }) else {
            return false;
        };
        publish(&snapshot);
        stats
    }
}

pub(crate) fn telemetry(snapshot: &mut Telemetry) {
    let Some(fan) = service() else {
        *snapshot = Telemetry::default();
        return;
    };
    if fan
        .locked(|state| snapshot.capture(&state.control.state))
        .is_none()
    {
        // SAFETY: A missing lock prevents worker creation, PWM requests and
        // releases. Only a frozen startup snapshot is visible in this case.
        unsafe { snapshot.capture(&(*fan.state.get()).control.state) };
    }
}

pub(crate) fn request(client: usize, mode: bool, value: u32) -> RequestResult {
    service()
        .and_then(|fan| {
            fan.locked(|state| {
                if !fan.program.pwm {
                    return RequestResult::Unavailable;
                }
                // SAFETY: This runs synchronously in the calling SMC client's context.
                let privileged = unsafe { kpi_kauth_getuid() } == 0;
                state.control.request(client, mode, value, privileged)
            })
        })
        .unwrap_or(RequestResult::Unavailable)
}

// SAFETY: The SMC client address is only an opaque identity for comparison.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_fan_release(client: usize) {
    if let Some(fan) = service() {
        fan.locked(|state| state.control.release(client));
    }
}

// Registration takes the baseline before display discovery. The worker is
// the only subsequent owner, including when registration was skipped.
static mut GPU: Option<Reporter> = None;

/// # Safety
/// Supply the boot-owned V3D counters and service exactly once before
/// launching the fan worker, as required by Reporter::new.
// SAFETY: root_search calls register_service once before pectin_fan_init.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sensor_start_gpu(sources: &'static Sources) {
    let slot = &raw mut GPU;
    // SAFETY: Registration has exclusive access until worker launch.
    let gpu = unsafe { &mut *slot };
    // SAFETY: The native service lends permanent sources under the caller contract.
    let reporter = gpu.insert(unsafe { Reporter::new(sources) });
    reporter.update();
}

unsafe extern "C" fn worker(arg: *mut c_void) {
    // SAFETY: The only creator passes permanent initialized storage and
    // stops modifying the program as soon as the thread starts.
    let fan = unsafe { &*arg.cast::<Fan>() };
    let slot = &raw mut GPU;
    // SAFETY: The only GPU registration precedes this single worker.
    // There are no other accesses to the reporter after initialization.
    let gpu = unsafe { &mut *slot };
    loop {
        // SAFETY: This IOKit thread can sleep and holds no lock here.
        unsafe { kpi_IOSleep(fan.program.period_ms) };
        if fan.poll(false)
            && let Some(reporter) = gpu
        {
            reporter.update();
        }
    }
}

/// # Safety
/// Call once during board discovery, before service publication. Keep the
/// configuration, mailbox, AVS mapping and RP1 base reader valid for
/// boot. Supply RP1's enumerated BAR or zero. Native calls must not unwind.
// SAFETY: root_search.cpp starts this after boot device, mailbox and RP1 setup.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_init(
    config: &'static Config,
    mailbox: &'static Channel,
    avs: &'static Mapping,
    rp1_base: extern "C" fn() -> u64,
) -> bool {
    let mut mode = 3_u32;
    // SAFETY: The key is static and the output is a private four-byte word.
    unsafe { kpi_PE_parse_boot_argn(c"pi5_fan".as_ptr(), (&raw mut mode).cast(), 4) };
    let slot = (&raw mut STORAGE).cast::<Fan>();
    // SAFETY: One discovery thread initializes this aligned static slot in
    // place, before either the worker or SMC has received its address.
    let fan = unsafe {
        slot.write(Fan {
            config,
            mailbox,
            avs,
            lock: ptr::null_mut(),
            io: Banks::default(),
            program: Program::default(),
            // SAFETY: State contains integers, bools and Condition, whose
            // zero discriminant is Unobserved. A constant initial image
            // avoids a freestanding aggregate copy through x18.
            state: UnsafeCell::new(const { core::mem::zeroed() }),
        });
        &mut *slot
    };
    fan.program = fan.state.get_mut().control.start(
        config,
        mode,
        |route, valid| {
            if let Some(platform) = Platform::current() {
                platform.set(c"Pi5FanRoute", Property::Text(route));
                platform.set(c"Pi5FanCurveValid", Property::Flag(valid));
            }
            // SAFETY: One lock allocation at startup. It lives for boot.
            fan.lock = unsafe { kpi_IOLockAlloc() };
            Board {
                base: rp1_base(),
                page_mask: 16383,
                has_lock: !fan.lock.is_null(),
            }
        },
        &mut fan.io,
    );
    let mut active = false;
    if !fan.lock.is_null() {
        fan.poll(true);
        active = fan.state.get_mut().control.state.active;
        // SAFETY: On success only the locked state may subsequently change.
        // A null result guarantees that no worker has obtained the pointer.
        if unsafe { kpi_IOCreateThread(worker, slot.cast()) }.is_null() && active {
            // SAFETY: Launch failed and SMC cannot see the instance yet.
            let fan = unsafe { &mut *slot };
            let control = &mut fan.state.get_mut().control;
            control.worker_failed(&mut fan.program, &fan.io);
            let mut report = Report::default();
            control.snapshot(&mut report);
            publish(&report);
            active = false;
        }
    }
    SERVICE.store(slot, Ordering::Release);
    active
}
