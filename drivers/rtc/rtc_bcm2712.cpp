// IORTC adapter for the Pi 5 / CM5 DA9091 clock.
#ifdef PECTIN_CPP_REFERENCE
#include "pmic_clock.hpp"
#else
#include "../../crates/driver-rtc/native/rtc_policy.hpp"
#endif
#include "platform.hpp"
#include "vc_mailbox.hpp"
#include "boot_device.hpp"

namespace pectin::rtc {
namespace {

constexpr char name[] = "PectinRTC";
constexpr uint32_t object_bytes = 512;
CustomMetaClass metadata{};
IOService *service{};
IOLock *clock_lock{};
#ifdef PECTIN_CPP_REFERENCE
struct Firmware {
    static bool get(uint32_t reg, uint32_t &out) noexcept { return mbox::get_rtc_reg(reg, &out); }
    static bool set(uint32_t reg, uint32_t value) noexcept { return mbox::set_rtc_reg(reg, value); }
};
Clock<Firmware> clock{};
unsigned rejected{};
#else
MailboxClock<mbox::rtc_mailbox> clock{};
#endif

// timed reads the calendar as kern.monotonicclock_usecs plus the offset in
// kern.monotoniclock_offset_usecs. It takes a monotonic clock that went back,
// or a zero offset, for a reset, and a jump ahead for time that passed. Apple's
// PL031 driver counts from zero at every boot, so this clock goes on from the
// last boot by the DA9091 instead, like a Mac's clock that keeps counting across
// restarts. Both count mach_continuous_time.
struct Monotonic {
    uint64_t base_usecs{};
    uint64_t start{};
} monotonic{};
#ifdef PECTIN_CPP_REFERENCE
bool has_monotonic{};
int64_t calendar_offset{};
bool start_unsaved{};
#endif
SysctlOid seconds_oid{}, usecs_oid{}, offset_oid{};

uint64_t monotonic_usecs() noexcept {
    uint64_t ns = 0;
    kpi_absolutetime_to_nanoseconds(kpi_mach_continuous_time() - monotonic.start, &ns);
    return monotonic.base_usecs + ns / 1000u;
}

void publish_time(IOService *target, Sample value) noexcept {
    if (!target || !value.readable) return;
    kpi_IORegistryEntry_setPropU64(target, "RTCEpochSeconds", value.raw, 64);
    kpi_IORegistryEntry_setPropBool(target, "RTCTimeValid", value.valid());
}

#ifndef PECTIN_CPP_REFERENCE
void publish_snapshot(IOService *target, const Snapshot &state, const BatteryReport &report) noexcept {
#else
void publish_snapshot(IOService *target, const Snapshot &state) noexcept {
#endif
    const auto &battery = state.battery;
    const auto number = [target](const char *key, uint32_t value) {
        kpi_IORegistryEntry_setPropU64(target, key, value, 32);
    };
    publish_time(target, state.time);
#ifndef PECTIN_CPP_REFERENCE
    kpi_IORegistryEntry_setPropBool(target, "RTCBatteryPresent", report.present);
    if (battery.bbat_ok) {
        number("RTCBatteryMicrovolts", battery.bbat_uv);
        number("RTCBatteryMillivolts", report.battery_mv);
    }
    if (battery.chg_ok) {
        number("RTCChargeMicrovolts", battery.chg_uv);
        number("RTCChargeMillivolts", report.charge_mv);
    }
#else
    kpi_IORegistryEntry_setPropBool(target, "RTCBatteryPresent", is_battery_present(battery));
    if (battery.bbat_ok) {
        number("RTCBatteryMicrovolts", battery.bbat_uv);
        number("RTCBatteryMillivolts", uv_to_mv(battery.bbat_uv));
    }
    if (battery.chg_ok) {
        number("RTCChargeMicrovolts", battery.chg_uv);
        number("RTCChargeMillivolts", uv_to_mv(battery.chg_uv));
    }
#endif
    if (battery.chg_range_ok) {
        number("RTCChargeMinMicrovolts", battery.chg_min_uv);
        number("RTCChargeMaxMicrovolts", battery.chg_max_uv);
    }
    if (state.alarm_known) number("RTCAlarmEnabled", state.alarm & 1);
}

long read_seconds(void *) noexcept {
    // A writer must not publish a newer value between this sample and its publication.
    platform::ScopedIoLock guard(clock_lock);
    const auto value = clock.sample();
    publish_time(service, value);
    return value.seconds();
}

void read_utc(void *self, unsigned long *seconds, unsigned int *ns) noexcept {
    const auto time = read_seconds(self);
    if (seconds) *seconds = static_cast<unsigned long>(time);
    if (ns) *ns = 0;
}

void store(uint64_t seconds, uint32_t ns, const int64_t *new_offset = nullptr) noexcept {
#ifndef PECTIN_CPP_REFERENCE
    StoreResult write;
    {
        platform::ScopedIoLock guard(clock_lock);
        const Operations ops{monotonic_usecs, now_usec, [](uint32_t written) noexcept {
            publish_time(service, {written, true, true});
        }};
        write = clock.store(seconds, ns, new_offset, ops);
        if (write.warn_unsaved)
            klog("[pectin:rtc] could not save the monotonic clock's start\n");
    }
    if (write.warn_invalid) klog("[pectin:rtc] time outside PMIC range\n");
    const auto result = write.change;
    const auto written = write.written;
#else
    Change result;
    uint32_t written = 0;
    {
        platform::ScopedIoLock guard(clock_lock);
        // Keep the converted time and its saved start together across competing IORTC and sysctl writes.
        if (new_offset) {
            calendar_offset = *new_offset;
            if (!offset::to_calendar(calendar_offset, monotonic_usecs(), seconds, ns)) return;
        } else if (has_monotonic) {
            calendar_offset = offset::from_calendar(seconds, ns, monotonic_usecs());
        }
        result = clock.update(seconds, ns, now_usec(), written);
        if (result == Change::stored) publish_time(service, {written, true});
        if (has_monotonic && (result == Change::stored || result == Change::deferred) &&
            !clock.save_start(calendar_offset) && !start_unsaved) {
            start_unsaved = true;
            klog("[pectin:rtc] could not save the monotonic clock's start\n");
        }
        if (result == Change::invalid) {
            if (rejected >= 8) return;
            ++rejected;
        }
    }
    if (result == Change::invalid) klog("[pectin:rtc] time outside PMIC range\n");
#endif
    if (result == Change::failed) klog("[pectin:rtc] firmware write failed\n");
    if (result == Change::stored) klog("[pectin:rtc] wrote %u seconds\n", written);
}

void write_seconds(void *, long seconds) noexcept {
    // Negative signed epochs convert outside the valid firmware range.
    store(static_cast<uint64_t>(seconds), 0);
}

void write_utc(void *, unsigned long seconds, unsigned int ns) noexcept {
    store(seconds, ns);
}

// timed adjusts the offset as it learns the time, and the clock follows it.
int offset_handler(SysctlOid *oid, void *, int, SysctlReq *req) noexcept {
    int64_t value;
    {
        platform::ScopedIoLock guard(clock_lock);
#ifndef PECTIN_CPP_REFERENCE
        value = clock.offset();
#else
        value = calendar_offset;
#endif
    }
    const int error = kpi_sysctl_handle_quad(oid, &value, 0, req);
    if (error || !req->newptr) return error;
    store(0, 0, &value);
    return 0;
}

int seconds_handler(SysctlOid *oid, void *, int, SysctlReq *req) noexcept {
    uint64_t seconds = monotonic_usecs() / offset::kUsecPerSec;
    return kpi_sysctl_handle_opaque(oid, &seconds, sizeof seconds, req);
}

// A caller with room for both also gets the mach_absolute_time of the reading.
int usecs_handler(SysctlOid *oid, void *, int, SysctlReq *req) noexcept {
    uint64_t sample[2] = {monotonic_usecs(), kpi_mach_absolute_time()};
    const size_t size = req->oldlen > sizeof sample[0] ? sizeof sample : sizeof sample[0];
    return kpi_sysctl_handle_opaque(oid, sample, static_cast<int>(size), req);
}

void define(SysctlOid &oid, const char *name, int kind, SysctlHandler handler, const char *format,
            const char *description) noexcept {
    oid.parent = kpi_sysctl__kern_children;
    oid.number = kSysctlAutoNumber;
    oid.kind = kind | kSysctlKernel | kSysctlVersion2;
    oid.name = name;
    oid.handler = handler;
    oid.format = format;
    oid.description = description;
    oid.version = kSysctlOidVersion;
}

// Takes the monotonic clock over from Apple's PL031 driver. Apple's virtual
// platform clock offers the offset itself, and then it stays in charge. Like
// in Apple's driver any user may write the offset: timed does not run as root.
void register_calendar() noexcept {
    uint64_t current = 0;
    size_t size = sizeof current;
    if (!kpi_kernel_sysctlbyname("kern.monotoniclock_offset_usecs", &current, &size, nullptr, 0))
        return;
    size = sizeof current;
    if (kpi_kernel_sysctlbyname("kern.monotonicclock_usecs", &current, &size, nullptr, 0)) {
        klog("[pectin:rtc] no PL031 monotonic clock, calendar offset not offered\n");
        return;
    }
    {
        // IORTC is live. Serialize the fresh sample and calendar setup with its writes.
        platform::ScopedIoLock guard(clock_lock);
        const auto time = clock.sample();
        monotonic.start = kpi_mach_continuous_time();
#ifndef PECTIN_CPP_REFERENCE
        const auto origin = clock.begin(time, current);
        monotonic.base_usecs = origin.base_usecs;
        if (time.valid()) klog("[pectin:rtc] monotonic clock counts from %u\n", origin.start);
#else
        if (time.valid()) {
            const uint32_t start = clock.start(time);
            monotonic.base_usecs = (time.seconds() - start) * offset::kUsecPerSec;
            calendar_offset = static_cast<int64_t>(start * offset::kUsecPerSec);
            klog("[pectin:rtc] monotonic clock counts from %u\n", start);
        } else {
            monotonic.base_usecs = current;
        }
        has_monotonic = true;
#endif
    }

    kpi_sysctl_unregister_oid(&kpi_pl031_sysctl_monotonicclock);
    kpi_sysctl_unregister_oid(&kpi_pl031_sysctl_monotonicclock_usecs);
    define(seconds_oid, "monotonicclock", kSysctlTypeInt | kSysctlRead, seconds_handler, "IU",
           "elapsed time");
    define(usecs_oid, "monotonicclock_usecs", kSysctlTypeQuad | kSysctlRead, usecs_handler, "Q",
           "elapsed time");
    define(offset_oid, "monotoniclock_offset_usecs",
           kSysctlTypeQuad | kSysctlRead | kSysctlWrite | kSysctlAnybody, offset_handler, "Q",
           "calendar time offset");
    kpi_sysctl_register_oid(&seconds_oid);
    kpi_sysctl_register_oid(&usecs_oid);
    kpi_sysctl_register_oid(&offset_oid);
}

// Does nothing, as in Apple's virtual platform clock: macOS sets no alarm time
// here, and the register holds the clock's start.
void alarm(void *, IOOptionBits) noexcept {}

// Use the shared kernel interface layer for the five IORTC methods.
IOService *attach_clock(IOService *provider) noexcept {
    void *module = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    const auto ok = metadata.init(name, &kpi_gMetaClass_IORTC, object_bytes,
                                  [](const OSMetaClass *) -> OSObject * { return nullptr; });
    if (module) kpi_OSMetaClass_postModLoad(module);
    if (!ok) return nullptr;

    auto *methods = clone_vtable(kpi_vtable_IORTC, kpi::kVtableSlotsIORTC);
    if (!methods) return nullptr;
    auto no_destroy = +[](void *) noexcept {};
    set_vslot(methods, kpi::kSlotDtorD0, no_destroy);
    set_vslot(methods, kpi::kSlotDtorD1, no_destroy);
    set_vslot(methods, kpi::kSlotGetMetaClass, +[](const void *) noexcept -> const OSMetaClass * {
        return metadata.as_meta();
    });
    set_vslot(methods, kpi::kSlotRtcGetGMTTimeOfDay, read_seconds);
    set_vslot(methods, kpi::kSlotRtcSetGMTTimeOfDay, write_seconds);
    set_vslot(methods, kpi::kSlotRtcGetUTCTimeOfDay, read_utc);
    set_vslot(methods, kpi::kSlotRtcSetUTCTimeOfDay, write_utc);
    set_vslot(methods, kpi::kSlotRtcSetAlarmEnable, alarm);

    auto *instance = static_cast<IOService *>(kpi_IOMallocData(object_bytes));
    if (!instance) return nullptr;
    mem_zero(instance, object_bytes);
    kpi_IORTC_ctor(instance, metadata.as_meta());
    install_vptr(instance, methods);
    kpi_OSMetaClass_instanceConstructed(metadata.as_meta());
    if (kpi_IOService_init(instance, nullptr) && kpi_IOService_attach(instance, provider))
        return instance;
    kpi_IOFreeData(instance, object_bytes);
    return nullptr;
}

// A virtual clock may still have sysctl clients. Keep the references for
// the life of this boot, even if termination is asynchronous.
void retire_previous_clocks(IOService *replacement) noexcept {
    static IOService *retained[8]{};
    constexpr IOOptionBits required = 1;
    for (auto &slot : retained) {
        auto *query = kpi_IOService_serviceMatching("IORTC", nullptr);
        if (!query) return;
        auto *found = kpi_IOService_copyMatchingService(query);
        kpi_OSObject_release(reinterpret_cast<OSObject *>(query));
        if (!found) return;
        if (found == replacement) {
            kpi_OSObject_release(reinterpret_cast<OSObject *>(found));
            return;
        }
        slot = found;
        if (!kpi_IOService_terminate(found, required)) return;
    }
}

} // namespace

bool register_rtc() noexcept {
    if (service) return true;
    int enabled = 1;
    if (kpi_PE_parse_boot_argn("pectin_rtc", &enabled, sizeof enabled) && !enabled) return false;
    if (!mbox::is_ready()) return false;
    uint32_t charge = 0;
    if (bootdev::rtc_charge_microvolts(charge) && !clock.charge(charge))
        klog("[pectin:rtc] firmware did not set battery charging to %u uV\n", charge);
    const auto initial = clock.inspect();
    if (!initial.time.readable) return false;

    auto *resources = kpi_IOService_getResourceService();
    if (!resources) return false;
    if (!clock_lock) clock_lock = kpi_IOLockAlloc();
    if (!clock_lock) return false;
    auto *instance = attach_clock(resources);
    if (!instance) return false;
    retire_previous_clocks(instance);
    kpi_IORegistryEntry_setName(instance, name, nullptr);
    kpi_IORegistryEntry_setPropStr(instance, "IOClass", name);
#ifndef PECTIN_CPP_REFERENCE
    char status[64]{};
    const auto report = pectin_rtc_report(initial.battery, status, sizeof status);
    publish_snapshot(instance, initial, report);
#else
    publish_snapshot(instance, initial);
#endif
    service = instance;
    kpi_IOService_start(instance, resources);
    kpi_IOService_registerService(instance, 0);
    kpi_IOService_publishResource("IORTC", reinterpret_cast<OSObject *>(instance));

#ifdef PECTIN_CPP_REFERENCE
    char status[64]{};
    format_battery_summary(initial.battery, status, sizeof status);
#endif
    klog("[pectin:rtc] DA9091 clock %u seconds, %s\n", initial.time.seconds(), status);
    register_calendar();
    if (initial.time.valid()) kpi_clock_initialize_calendar();
    return true;
}

} // namespace pectin::rtc
