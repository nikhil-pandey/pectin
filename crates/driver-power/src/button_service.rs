//! Pi 5 power button service from drivers/power/pwrbtn_bcm2712.cpp at 120255f4.
//! IOHIDFamily delivers Consumer/Power edges. macOS chooses their meaning.
#![allow(
    unsafe_code,
    reason = "Boot-owned HID service, work-loop callbacks and BCM2712 registers"
)]

mod sys;

use crate::button::{
    self, CONSUMER, Edge, HidKeyEvent, Mode, POWER, PWR_GPIO_BIT, PinFields, PressStats, Samples,
    Timing,
};
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};
use pectin_kernel_iokit::{
    Mapping,
    class::{self, Definition, MetaClass},
    clone_vtable, log_words, with_module_handle,
};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply, readings};
use sys::*;

const FAMILY: &CStr = c"com.apple.iokit.IOHIDFamily";
const NAME: &CStr = c"PectinPi5PowerButton";
const CONTROL: u32 = 1;
const PAGE_FIELD: u32 = 0x30000;
const USAGE_FIELD: u32 = 0x30001;
const GIO_BASE: u64 = 0x10_7d50_8500;
const DATA: usize = 4;
const DIRECTION: usize = 8;
const EDGE_CONFIG: usize = 0x0c;
const EDGE_INSENSITIVE: usize = 0x10;
const MASK: usize = 0x14;
const STATUS: usize = 0x1c;
const INTID: u64 = 276;
const PIN_C0: PinFields = PinFields {
    mux_off: 0x08,
    mux_shift: 16,
    pull_off: 0x20,
    pull_shift: 24,
};
const PIN_D0: PinFields = PinFields {
    mux_off: 0x04,
    mux_shift: 16,
    pull_off: 0x14,
    pull_shift: 4,
};

// Checks carried over from native/button_policy.hpp.
const _: () = {
    assert!(GIO_BASE == 0x107d508500 && DATA == 4 && DIRECTION == 8 && PWR_GPIO_BIT == 1 << 20);
    assert!(
        PIN_C0.mux_off == 8
            && PIN_C0.mux_shift == 16
            && PIN_C0.pull_off == 0x20
            && PIN_C0.pull_shift == 24
    );
    assert!(
        PIN_D0.mux_off == 4
            && PIN_D0.mux_shift == 16
            && PIN_D0.pull_off == 0x14
            && PIN_D0.pull_shift == 4
    );
    assert!(
        CONSUMER == 0xc
            && CONTROL == 1
            && POWER == 0x30
            && PAGE_FIELD == 0x30000
            && USAGE_FIELD == 0x30001
    );
};

struct History {
    samples: Samples,
    stats: PressStats,
    poll_ms: u32,
    mode: Mode,
}

// Startup initializes these before the corresponding callbacks are installed.
// The work loop alone mutates HISTORY. copyEvent reads the published bit even
// during synchronous dispatch. The IRQ only acknowledges GIO and arms TIMER.
static mut CLASS: MetaClass = MetaClass::EMPTY;
static mut WORK_LOOP: Object = ptr::null_mut();
static mut TIMER: Object = ptr::null_mut();
static mut GIO: Mapping = Mapping::EMPTY;
static mut HISTORY: MaybeUninit<History> = MaybeUninit::uninit();
static mut STARTED: bool = false;
static REPORTED: AtomicBool = AtomicBool::new(false);
static IRQ: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}
unsafe extern "C" fn no_destroy(_: Object) {}
unsafe extern "C" fn meta(_: *const c_void) -> *const c_void {
    (&raw const CLASS).cast()
}
unsafe extern "C" fn work_loop(_: *const c_void) -> Object {
    // SAFETY: The event service owns its permanent loop before start.
    unsafe { WORK_LOOP }
}
unsafe extern "C" fn usage_page(_: Object) -> u32 {
    CONSUMER
}
unsafe extern "C" fn usage(_: Object) -> u32 {
    CONTROL
}
unsafe extern "C" fn handle_start(service: Object, provider: Object) -> bool {
    // SAFETY: IOHIDFamily lends both objects during its start transaction.
    unsafe { !WORK_LOOP.is_null() && kpi_pwrbtn_IOHIDEventService_handleStart(service, provider) }
}

unsafe extern "C" fn copy_event(_: Object, kind: u32, matching: Object, _: u32) -> Object {
    // SAFETY: A non-null matching event is live for the call. The caller
    // owns the new keyboard event and is responsible for releasing it.
    unsafe {
        let has = !matching.is_null();
        let field = |id| {
            if has {
                kpi_pwrbtn_IOHIDEvent_getIntegerValue(matching, id, 0) as u32
            } else {
                0
            }
        };
        let key = button::copy_event(
            kind,
            has,
            field(PAGE_FIELD),
            field(USAGE_FIELD),
            REPORTED.load(Ordering::Relaxed),
        );
        if !key.send {
            return ptr::null_mut();
        }
        kpi_pwrbtn_IOHIDEvent_keyboardEvent(
            kpi_mach_absolute_time(),
            key.page,
            key.usage,
            key.down,
            0,
        )
    }
}

unsafe fn make_class(slots: &[u32; 9]) -> Object {
    // SAFETY: The loader checks the complete 26B131 service table and all
    // eight indices before linking. This transaction runs once at startup.
    unsafe {
        let rc = kpi_OSKextLoadKextWithIdentifier(FAMILY.as_ptr());
        let parent = (&raw const kpi_pwrbtn_gMetaClass_IOHIDEventService).cast();
        let base = kpi_OSMetaClass_getClassSize(parent);
        if rc != 0 || !(1..=0x400).contains(&base) {
            log_words(c"[pectin:power] IOHIDFamily load rc=0x%x, IOHIDEventService size 0x%x: not starting\n",&[rc as u32 as u64,base.into()]);
            return ptr::null_mut();
        }
        let bytes = base.next_multiple_of(16) + 16;
        let definition = Definition {
            name: NAME.as_ptr(),
            parent,
            bytes,
            factory: no_factory as *const () as u64,
        };
        let storage = &raw mut CLASS;
        let Some((ok, post)) = with_module_handle(FAMILY, || {
            class::initialize(
                storage,
                &raw const kpi_vtable_OSMetaClass,
                definition,
                |n| kpi_IOMallocData(n),
                |m, name, p, n| kpi_OSMetaClass_ctor(m, name, p, n),
            )
        }) else {
            log_words(c"[pectin:power] IOHIDFamily preModLoad failed\n", &[]);
            return ptr::null_mut();
        };
        if !ok || post != 0 {
            log_words(
                c"[pectin:power] metaclass init=%u postModLoad rc=0x%x\n",
                &[ok.into(), post as u32 as u64],
            );
            return ptr::null_mut();
        }
        let [
            count,
            d1,
            d0,
            get_meta,
            get_loop,
            start,
            page,
            primary,
            copy,
        ] = *slots;
        let table = clone_vtable(&raw const kpi_pwrbtn_vtable_IOHIDEventService, count, |n| {
            kpi_IOMallocData(n)
        });
        if table.is_null() {
            return ptr::null_mut();
        }
        for (slot, method) in [
            (d1, no_destroy as *const ()),
            (d0, no_destroy as *const ()),
            (get_meta, meta as *const ()),
            (get_loop, work_loop as *const ()),
            (start, handle_start as *const ()),
            (page, usage_page as *const ()),
            (primary, usage as *const ()),
            (copy, copy_event as *const ()),
        ] {
            table.add(slot as usize).write(method as u64);
        }
        let obj = kpi_IOMallocData(bytes as usize);
        if obj.is_null() {
            return ptr::null_mut();
        }
        // Keep the zeroing word-wise to avoid a freestanding memset using x18.
        for i in 0..(bytes as usize / 8) {
            obj.cast::<u64>().add(i).write_volatile(0)
        }
        kpi_pwrbtn_IOHIDEventService_ctor(obj, storage.cast());
        obj.cast::<*mut u64>().write(table);
        kpi_OSMetaClass_instanceConstructed(storage.cast());
        if !kpi_pwrbtn_IOHIDEventService_init(obj, ptr::null_mut()) {
            log_words(c"[pectin:power] IOHIDEventService::init failed\n", &[]);
            return ptr::null_mut();
        }
        obj
    }
}

unsafe fn report(
    service: Object,
    key: HidKeyEvent,
    edge_us: u64,
    presses: u32,
    hold: u64,
    hid: bool,
) {
    // SAFETY: The work loop owns the live service. All registry and log
    // strings are static. Dispatch borrows the event for this call only.
    unsafe {
        kpi_IORegistryEntry_setPropBool(service, c"ButtonDown".as_ptr(), key.down);
        kpi_IORegistryEntry_setPropU64(service, c"PressCount".as_ptr(), presses.into(), 32);
        if !key.down {
            kpi_IORegistryEntry_setPropU64(service, c"LastHoldMs".as_ptr(), hold, 64);
        }
        if key.send {
            let mut time = 0;
            kpi_nanoseconds_to_absolutetime(edge_us.wrapping_mul(1000), &mut time);
            let event = kpi_pwrbtn_IOHIDEvent_keyboardEvent(time, key.page, key.usage, key.down, 0);
            if !event.is_null() {
                kpi_pwrbtn_IOHIDEventService_dispatchEvent(service, event, 0);
                kpi_OSObject_release(event);
            } else {
                let action = if key.down { c"press" } else { c"release" };
                log_words(
                    c"[pectin:power] IOHIDEvent::keyboardEvent returned NULL (%s not reported)\n",
                    &[action.as_ptr() as u64],
                );
            }
        }
        let suffix = match (hid, key.down) {
            (false, _) => c" (observe only)",
            (true, true) => c" -> HID Consumer/Power down",
            (true, false) => c" -> HID Consumer/Power up",
        };
        if key.down {
            log_words(
                c"[pectin:power] power button DOWN (#%u)%s\n",
                &[presses.into(), suffix.as_ptr() as u64],
            );
        } else {
            log_words(
                c"[pectin:power] power button UP after %llu ms%s\n",
                &[hold, suffix.as_ptr() as u64],
            );
        }
    }
}

unsafe fn registers() -> &'static Mapping {
    let mapping = &raw const GIO;
    // SAFETY: The caller runs after mapping and publication. No further
    // changes to the mapping are permitted once the service has started.
    unsafe { &*mapping }
}

unsafe extern "C" fn poll(service: Object, timer: Object) {
    // SAFETY: Only this serialized timer action advances HISTORY. End the
    // mutable borrow before publishing properties or dispatching HID events.
    unsafe {
        let data = registers().read32(DATA);
        let mut uptime = 0;
        let mut ns = 0;
        kpi_clock_get_uptime(&mut uptime);
        kpi_absolutetime_to_nanoseconds(uptime, &mut ns);
        let (sample, presses, hold, hid, poll_ms) = {
            let history = &raw mut HISTORY;
            let history = (*history).assume_init_mut();
            let sample = history.samples.poll(
                &mut history.stats,
                data,
                ns / 1000,
                REPORTED.load(Ordering::Relaxed),
                history.mode,
            );
            (
                sample,
                history.stats.presses,
                history.stats.last_hold_ms,
                matches!(history.mode, Mode::On),
                history.poll_ms,
            )
        };
        let changed = !matches!(sample.edge, Edge::None);
        if changed {
            REPORTED.store(sample.key.down, Ordering::Relaxed)
        }
        if sample.just_armed {
            kpi_IORegistryEntry_setPropBool(service, c"Armed".as_ptr(), true);
            log_words(c"[pectin:power] PWR_GPIO idle high: armed\n", &[]);
        }
        if changed {
            report(service, sample.key, sample.edge_us, presses, hold, hid)
        }
        if !IRQ.load(Ordering::Acquire) || sample.pending {
            kpi_IOTimerEventSource_setTimeoutMS(timer, poll_ms);
        }
    }
}

unsafe extern "C" fn interrupt(_: Object, _: Object, _: Object, _: i32) {
    // SAFETY: GIO and the timer are permanent before handler registration.
    // STATUS is write-one-to-clear. Leave all other interrupt lines alone.
    unsafe {
        let gio = registers();
        if gio.read32(STATUS) & PWR_GPIO_BIT != 0 {
            gio.write32(STATUS, PWR_GPIO_BIT);
            if !TIMER.is_null() {
                kpi_IOTimerEventSource_setTimeoutMS(TIMER, 1);
            }
        }
    }
}

fn map(mapping: &mut Mapping, base: u64, bytes: usize) -> bool {
    mapping.map(base, bytes, |address, length| {
        // SAFETY: All callers supply BCM2712 register windows. Mapping
        // rounds the request to full pages and accounts for the offset.
        unsafe { kpi_ml_io_map(address, length) }
    })
}

unsafe fn enable_interrupts() {
    let mut l2 = Mapping::EMPTY;
    if !map(&mut l2, 0x10_7d50_8400, 0x10) {
        return;
    }
    // SAFETY: The registry lookup owns a boot reference when cast succeeds.
    // GIO is already mapped, the IRQ handler has no borrowed context and
    // EL2 preserves all registers except the status in x0.
    unsafe {
        let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/gio-intc".as_ptr());
        if entry.is_null() {
            return;
        }
        let nub = kpi_OSMetaClassBase_metaCast(entry, c"IOService".as_ptr());
        if nub.is_null() {
            kpi_OSObject_release(entry);
            return;
        }
        if kpi_IOService_registerInterrupt(nub, 0, nub, interrupt, ptr::null_mut()) != 0 {
            return;
        }
        let mut status = 0x7777_0008u64;
        if kpi_IOService_enableInterrupt(nub, 0) == 0 {
            core::arch::asm!("hvc #0",inout("x0") status,in("x1") INTID,in("x2") 1u64,options(nostack));
        }
        if status != 0 {
            kpi_IOService_unregisterInterrupt(nub, 0);
            return;
        }
        let gio = registers();
        let ei = gio.read32(EDGE_INSENSITIVE) & !PWR_GPIO_BIT;
        let ec = gio.read32(EDGE_CONFIG) | PWR_GPIO_BIT;
        let mask = gio.read32(MASK) | PWR_GPIO_BIT;
        gio.write32(STATUS, PWR_GPIO_BIT);
        gio.write32(EDGE_INSENSITIVE, ei);
        gio.write32(EDGE_CONFIG, ec);
        gio.write32(MASK, mask);
        l2.write32(0x0c, 1);
        IRQ.store(true, Ordering::Release);
        log_words(
            c"[pectin:power] PWR_GPIO edge interrupt enabled (GIC INTID=%u)\n",
            &[INTID],
        );
    }
}

fn log_pins(channel: &Channel) {
    // Preserve all six telemetry queries, even though only the revision
    // determines which pinctrl range is safe to read.
    let ready = channel.ready();
    let revision = channel.revision();
    readings(
        |words| matches!(channel.exchange(words), Reply::Received),
        ready,
    );
    let (model, fields, bytes) = if pectin_platform_bcm2712::is_d0(revision) {
        (c"D0", PIN_D0, 0x20)
    } else {
        (c"C0", PIN_C0, 0x30)
    };
    let mut pc = Mapping::EMPTY;
    if !map(&mut pc, 0x10_7d50_4100, bytes) {
        return;
    }
    // SAFETY: The C0 pull offset would cause an AXI SError on D0. Both
    // selected offsets lie inside the revision-specific pinctrl mapping.
    unsafe {
        let pin = fields.decode(
            pc.read32(fields.mux_off as usize),
            pc.read32(fields.pull_off as usize),
        );
        log_words(c"[pectin:power] pinctrl gpio20 (read only, %s): fsel=%u pull=%u (fsel 0 = GPIO, pull 2 = up)\n",&[model.as_ptr() as u64,pin.fsel.into(),pin.pull.into()]);
    }
}

fn argument(name: &CStr, mut value: i32) -> (bool, i32) {
    // SAFETY: Each numeric boot argument fits the supplied four-byte cell.
    let found = unsafe { kpi_PE_parse_boot_argn(name.as_ptr(), (&raw mut value).cast(), 4) };
    (found != 0, value)
}

unsafe fn publish(service: Object, timing: &Timing, hid: bool) {
    // SAFETY: The initialized service and all property strings live for
    // the boot. Numeric widths match the original IORegistry properties.
    unsafe {
        kpi_IORegistryEntry_setName(service, NAME.as_ptr(), ptr::null_mut());
        let text = |key: &CStr, value: &CStr| {
            kpi_IORegistryEntry_setPropStr(service, key.as_ptr(), value.as_ptr());
        };
        text(c"IOClass", NAME);
        text(c"Product", c"Raspberry Pi Power Button");
        text(c"Manufacturer", c"Raspberry Pi");
        kpi_IORegistryEntry_setPropBool(service, c"Built-In".as_ptr(), true);
        text(c"GPIO", c"gio 20 PWR_GPIO (active low, PMIC)");
        kpi_IORegistryEntry_setPropU64(
            service,
            c"DebounceMs".as_ptr(),
            timing.debounce_ms.into(),
            32,
        );
        kpi_IORegistryEntry_setPropU64(service, c"PollMs".as_ptr(), timing.poll_ms.into(), 32);
        text(c"Mode", if hid { c"hid" } else { c"observe" });
        kpi_IORegistryEntry_setPropBool(service, c"Armed".as_ptr(), false);
        kpi_IORegistryEntry_setPropBool(service, c"ButtonDown".as_ptr(), false);
        kpi_IORegistryEntry_setPropU64(service, c"PressCount".as_ptr(), 0, 32);
    }
}

/// Publish the Pi 5 side button using the stock HID usage and event service.
///
/// # Safety
/// Run on the serialized startup thread. Supply the permanent firmware
/// channel and the checked IOHIDEventService indices for this kernel.
pub unsafe fn start_button(channel: &Channel, slots: &[u32; 9]) -> bool {
    // SAFETY: Only this thread initializes the persistent mapping and
    // service state. No timer or interrupt runs before those writes.
    unsafe {
        if STARTED {
            return true;
        }
        let (found, value) = argument(c"pi5_pwrbtn", 1);
        let mode = button::parse_mode(found, value);
        if matches!(mode, Mode::Off) {
            log_words(
                c"[pectin:power] disabled (pi5_pwrbtn=0): PWR_GPIO not touched\n",
                &[],
            );
            return false;
        }
        let hid = matches!(mode, Mode::On);
        let (has_deb, deb) = argument(c"pi5_pwrbtn_debounce_ms", 0);
        let (has_poll, period) = argument(c"pi5_pwrbtn_poll_ms", 0);
        let mut samples = Samples::default();
        let timing = samples.configure(has_deb, deb, has_poll, period);
        REPORTED.store(false, Ordering::Relaxed);
        let gio = &raw mut GIO;
        let gio = &mut *gio;
        if !map(gio, GIO_BASE, 0x40) {
            log_words(c"[pectin:power] cannot map gio @0x%llx\n", &[GIO_BASE]);
            return false;
        }
        let data = gio.read32(DATA);
        let direction = gio.read32(DIRECTION);
        log_pins(channel);
        let line = button::line(data, direction);
        if !line.reachable {
            log_words(
                c"[pectin:power] gio reads all-ones (block not reachable): not starting\n",
                &[],
            );
            return false;
        }
        if !line.input {
            log_words(c"[pectin:power] PWR_GPIO (gio 20) is an output (IODIR=0x%08x): not starting, line left as is\n",&[direction.into()]);
            return false;
        }
        let level = if line.pressed {
            c"LOW (pressed)"
        } else {
            c"high (released)"
        };
        let action = if hid {
            c"HID power key"
        } else {
            c"observe only (pi5_pwrbtn=2)"
        };
        log_words(c"[pectin:power] PWR_GPIO gio 20 input, level %s (DATA=0x%08x IODIR=0x%08x), debounce %u ms, poll %u ms, %s\n",
            &[level.as_ptr() as u64,data.into(),direction.into(),timing.debounce_ms.into(),timing.poll_ms.into(),action.as_ptr() as u64]);

        let service = make_class(slots);
        if service.is_null() {
            return false;
        }
        (&raw mut HISTORY).write(MaybeUninit::new(History {
            samples,
            stats: PressStats::default(),
            poll_ms: timing.poll_ms,
            mode,
        }));
        let resources = kpi_IOService_getResourceService();
        WORK_LOOP = kpi_pwrbtn_IOWorkLoop_workLoop();
        TIMER = if WORK_LOOP.is_null() {
            ptr::null_mut()
        } else {
            kpi_IOTimerEventSource_create(0xff, service, poll)
        };
        if resources.is_null()
            || TIMER.is_null()
            || kpi_IOWorkLoop_addEventSource(WORK_LOOP, TIMER) != 0
        {
            log_words(c"[pectin:power] work loop / timer setup failed\n", &[]);
            return false;
        }
        publish(service, &timing, hid);
        if !kpi_IOService_attach(service, resources)
            || !kpi_pwrbtn_IOHIDEventService_start(service, resources)
        {
            log_words(c"[pectin:power] IOHIDEventService::start failed\n", &[]);
            return false;
        }
        STARTED = true;
        enable_interrupts();
        kpi_IOTimerEventSource_setTimeoutMS(TIMER, timing.poll_ms);
        log_words(c"[pectin:power] %s published (IOHIDEventService, usage page 0x%x/0x%x, key 0x%x/0x%x)\n",&[NAME.as_ptr() as u64,CONSUMER.into(),CONTROL.into(),CONSUMER.into(),POWER.into()]);
        true
    }
}
