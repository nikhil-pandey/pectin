/* BCM2712 VideoCore Property Mailbox implementation. */

#include "vc_mailbox.hpp"
#include "../../crates/driver-display/native/edid_modes.hpp"
#include "bus_contract.hpp"
#include "../../crates/platform-mailbox/native/mailbox.hpp"
#include "../../crates/platform-mailbox/native/clock_policy.hpp"
#include "platform.hpp"
#include "identity_guard.hpp"
#include "../../crates/driver-power/native/dvfs_policy.hpp"
#include "../../crates/driver-power/native/pmic_policy.hpp"
#include "../../crates/driver-rtc/native/rtc_policy.hpp"
#include "../../crates/platform-mailbox-channel/native/channel.hpp"
#include "vma2_kpi.hpp"

namespace pectin::mbox {

namespace {

/* Verified BCM2712 physical addresses (bcm2712-rpi-5-b.dtb).
 * Low-RAM DMA arena at 0x06000000 is clear of EEPROM image (<0x05000000),
 * optional initramfs (0x08000000), and XNU RAM (0x40000000+). */
inline constexpr uint64_t kVcMboxPhys  = 0x107c013880ULL;
inline constexpr uint64_t kMboxDmaPhys = 0x06000000ULL;
inline constexpr uint32_t kMboxDmaBytes = 0x1000u;   /* mapped DMA arena; bounds one property call */

inline constexpr uint32_t kMboxRegRead   = 0x00u;
inline constexpr uint32_t kMboxRegStatus = 0x18u;
inline constexpr uint32_t kMboxRegConfig = 0x1cu;
inline constexpr uint32_t kMboxRegWrite  = 0x20u;
inline constexpr uint32_t kMboxIrqData   = 0x00000001u; /* ARM_MC_IHAVEDATAIRQEN */
inline constexpr unsigned kMboxIntId     = 65u;         /* BCM2712 GIC SPI 33 */
inline constexpr uint32_t kMboxEmpty     = 0x40000000u;

inline constexpr uint32_t kTagGetBoardRev      = 0x00010002u;
inline constexpr uint32_t kTagGetBoardMac      = 0x00010003u;
inline constexpr uint32_t kTagGetBoardSerial   = 0x00010004u;
inline constexpr uint32_t kTagGetClockRate     = 0x00030002u;
inline constexpr uint32_t kTagGetMaxClockRate  = 0x00030004u;
inline constexpr uint32_t kTagGetTemperature   = 0x00030006u;
inline constexpr uint32_t kTagGetMinClockRate  = 0x00030007u;
inline constexpr uint32_t kTagGetMaxTemp       = 0x0003000au;
inline constexpr uint32_t kTagGetThrottled     = 0x00030046u;
inline constexpr uint32_t kTagGetClockMeasured = 0x00030047u;
inline constexpr uint32_t kTagSetClockState    = 0x00038001u;
inline constexpr uint32_t kTagSetClockRate     = 0x00038002u;
/* GET_GENCMD_RESULT: run a VideoCore "vcgencmd" command over the property channel (how
 * vcgencmd itself talks to the Pi 5 firmware, which has no VCHIQ gencmd service). */
inline constexpr uint32_t kTagGetGencmdResult  = 0x00030080u;
inline constexpr uint32_t kTagGetPrivateOtp    = 0x00030081u;
inline constexpr uint32_t kGencmdMaxString     = 1024u;   /* vcgencmd's MAX_STRING */

// The HEVC decoder and the ISP of the camera share an IOMMU, and the ISP must be
// idle while the decoder runs. Registers answer only with a running clock and
// firmware leaves these two on or off depending on the board, so the decoder
// votes for both itself.
inline constexpr uint32_t kClkIsp = 7u, kClkHevc = 11u;

struct State {
    bool ready;
    bool initialized;
    bool hevc_claimed; // The decoder owns both clocks for this boot. Written under g.lock.
    IOLock *lock;
    MmioRegion reg;
    MmioRegion dma;
    MmioRegion avs_tmon;
    uint32_t board_rev;
    clock_policy::Policy clocks; // g.lock covers a policy change and both firmware calls
    uint32_t arm_ceiling;        // read by governor and diagnostics without the mailbox
    uint32_t core_max_hz;
    bool thermal_throttled;
    bool arm_governed;
    bool irq_enabled;
    uint32_t irq_chan;
    IOSimpleLock *irq_lock;
    IOService *irq_nub;
};

State g{};

/* Property-channel call.
 *
 * The old version polled a fixed 500000 status reads for the reply and gave up
 * silently. A reply that arrives after that (a slow firmware call such as
 * wait_vsync, or firmware busy) stays in the read FIFO. The next call then took
 * that stale reply as its own, copied the shared DMA buffer before the firmware
 * had processed the new request (words[1] still 0 -> false), and left its own
 * reply queued for the call after: every later call failed. Symptoms on the
 * Pi (2026-12-09): GET_INFO telemetry reads 0 MHz / 0.0 C after the first few
 * minutes of uptime, and the thermal watchdog's get_temperature() fails
 * silently, so it can no longer throttle.
 *
 * Now: (1) before sending, wait for a reply still owed by a timed-out call and
 * drain anything left in the read FIFO; (2) accept only a reply that carries
 * our buffer address and channel; (3) time out on the clock (kReplyTimeoutUs),
 * not on an iteration count; (4) log the first failures, with the reason. */
uint32_t g_owed_replies = 0u;                     /* replies a timed-out call left behind */
uint32_t g_fail_logs = 0u;

void log_failure(const char *why, uint32_t tag, uint32_t status) noexcept {
    if (g_fail_logs >= 16u) return;
    ++g_fail_logs;
    klog("[pectin:mailbox] property call tag=0x%08x failed: %s (status=0x%08x owed=%u)\n",
         tag, why, status, g_owed_replies);
}

int64_t mbox_relay(bool enable) noexcept {
    register uint64_t x0 __asm__("x0") = 0x77770008ULL;
    register uint64_t x1 __asm__("x1") = kMboxIntId;
    register uint64_t x2 __asm__("x2") = enable ? 1u : 0u;
    __asm__ volatile("hvc #0" : "+r"(x0) : "r"(x1), "r"(x2) : "memory");
    return static_cast<int64_t>(x0);
}

void mbox_irq_handler(OSObject *, void *, IOService *, int) noexcept {
    if (!g.irq_lock) return;
    kpi_IOSimpleLockLock(g.irq_lock);
    g.reg.wr32(kMboxRegConfig, 0u);
    (void)kpi_thread_wakeup_prim(&g.irq_chan, false, 0);
    kpi_IOSimpleLockUnlock(g.irq_lock);
}

void setup_mbox_irq() noexcept {
    if (g.irq_enabled || !g.initialized) return;
    g.irq_lock = kpi_IOSimpleLockAlloc();
    if (!g.irq_lock) return;
    IORegistryEntry *entry = kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/mailbox");
    if (!entry) return;
    g.irq_nub = static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry, "IOService"));
    if (!g.irq_nub) {
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return;
    }
    auto *owner = reinterpret_cast<OSObject *>(g.irq_nub);
    if (kpi_IOService_registerInterrupt(g.irq_nub, 0, owner, mbox_irq_handler, nullptr) != kIOReturnSuccess) return;
    if (kpi_IOService_enableInterrupt(g.irq_nub, 0) != kIOReturnSuccess || mbox_relay(true) != 0) {
        (void)kpi_IOService_unregisterInterrupt(g.irq_nub, 0);
        return;
    }
    g.reg.wr32(kMboxRegConfig, 0u);
    g.irq_enabled = true;
    klog("[pectin:mbox] VideoCore mailbox interrupt enabled (GIC INTID=%u)\n", kMboxIntId);
}

void wait_mbox_data(uint64_t end_us) noexcept {
    if (!g.irq_enabled || !g.irq_lock) {
        udelay(1u);
        return;
    }
    const uint64_t now = now_usec();
    if (now >= end_us) return;
    uint64_t delta = 0;
    kpi_nanoseconds_to_absolutetime((end_us - now) * 1000ULL, &delta);
    const uint64_t abs_dl = kpi_mach_absolute_time() + delta;

    const bool irq = kpi_ml_set_interrupts_enabled(false);
    kpi_IOSimpleLockLock(g.irq_lock);
    int ws = 0;
    if ((g.reg.rd32(kMboxRegStatus) & kMboxEmpty) != 0u) {
        g.reg.wr32(kMboxRegConfig, kMboxIrqData);
        if ((g.reg.rd32(kMboxRegStatus) & kMboxEmpty) == 0u) {
            g.reg.wr32(kMboxRegConfig, 0u);
        } else {
            ws = kpi_assert_wait_deadline(&g.irq_chan, 0u, abs_dl);
        }
    }
    kpi_IOSimpleLockUnlock(g.irq_lock);
    kpi_ml_set_interrupts_enabled(irq);
    if (ws == kThreadWaiting) (void)kpi_thread_block(nullptr);
}

static_assert(kMboxDmaBytes == 4096 && kClkIsp == 7 && kClkHevc == 11);
static_assert(kTagSetClockState == 0x38001 && kTagSetClockRate == 0x38002);
constexpr property::Channel kChannel{
    []() noexcept { return g.ready; },
    []() noexcept { kpi_IOLockLock(g.lock); return g.hevc_claimed; },
    []() noexcept { kpi_IOLockUnlock(g.lock); },
    now_usec,
    []() noexcept { return g.reg.rd32(kMboxRegStatus); },
    []() noexcept { return g.reg.rd32(kMboxRegRead); },
    [](uint32_t message) noexcept { g.reg.wr32(kMboxRegWrite, message); },
    []() noexcept { udelay(1u); },
    wait_mbox_data,
    &g_owed_replies,
    [](const uint32_t *words, uint32_t count) noexcept {
        auto *dst = reinterpret_cast<volatile uint32_t *>(g.dma.raw());
        for (uint32_t i = 0; i < count; ++i) dst[i] = words[i];
        __asm__ volatile("dsb sy" ::: "memory");
        return static_cast<uint32_t>(kMboxDmaPhys);
    },
    []() noexcept { __asm__ volatile("dsb sy" ::: "memory"); },
    [](uint32_t *words, uint32_t count) noexcept {
        auto *src = reinterpret_cast<volatile uint32_t *>(g.dma.raw());
        for (uint32_t i = 0; i < count; ++i) words[i] = src[i];
    },
    log_failure,
};

constexpr property::Sender call_property{&kChannel, false};
constexpr property::Sender call_property_locked{&kChannel, true};

using clock_policy::Rates;

// Only ARM and V3D participate. These fixed-size property messages run
// inside the same mailbox transaction as the decision to change a rate.
template<uint32_t Id>
uint32_t clock_locked(uint32_t hz, uint32_t turbo = 0) noexcept {
    static_assert(Id == kClkArm || Id == kClkV3d);
    uint32_t actual = 0;
    const auto tag = hz ? kTagSetClockRate : kTagGetClockRate;
    if (!property::pectin_mailbox_clock(call_property_locked, tag, Id, hz, turbo, &actual)) return 0;
    if constexpr (Id == kClkArm) {
        if (hz) cpu_report::pectin_cpu_report_acknowledged(actual);
    }
    return actual;
}

bool clock_limited() noexcept {
    return __atomic_load_n(&g.thermal_throttled, __ATOMIC_ACQUIRE);
}

Rates apply_locked(bool arm, bool v3d, bool read_back) noexcept {
    const bool hot = clock_limited();
    const bool governed = __atomic_load_n(&g.arm_governed, __ATOMIC_ACQUIRE);
    const Rates rates = g.clocks.writes(hot, governed, arm, v3d);
    __atomic_store_n(&g.arm_ceiling, g.clocks.limits(hot).arm, __ATOMIC_RELEASE);
    Rates actual{};
    if (rates.arm || read_back) actual.arm = clock_locked<kClkArm>(rates.arm);
    if (rates.v3d || read_back) actual.v3d = clock_locked<kClkV3d>(rates.v3d);
    return actual;
}

uint32_t avs_sample() noexcept {
    return g.avs_tmon.valid() ? g.avs_tmon.rd32(0x200u) : 0u;
}

void thermal_watchdog_thread(void *) {
    constexpr uint64_t kPmPhys = 0x107d200000ULL;
    constexpr uint32_t kPmPassword = 0x5a000000u;
    constexpr uint32_t kPmRstc = 0x1cu;
    constexpr uint32_t kPmWdog = 0x24u;
    MmioRegion pm_wdt{};
    uint32_t wdt_sec = 0u;
    if (kpi_PE_parse_boot_argn("pi5_hw_wdt", &wdt_sec, sizeof(wdt_sec)) && wdt_sec != 0u) {
        if (wdt_sec == 1u) wdt_sec = 15u;
        else if (wdt_sec < 5u) wdt_sec = 5u;
        else if (wdt_sec > 15u) wdt_sec = 15u;
        if (pm_wdt.map(kPmPhys, 0x1000u)) {
            pm_wdt.wr32(kPmWdog, kPmPassword | (wdt_sec << 16));
            pm_wdt.wr32(kPmRstc, kPmPassword | (pm_wdt.rd32(kPmRstc) & 0xffffffcfu) | 0x20u);
            klog("[pectin:wdt] BCM2712 hardware watchdog armed (timeout=%us, pet=5s)\n", wdt_sec);
        }
    }
    for (;;) {
        kpi_IOSleep(5000u);
        if (pm_wdt.valid()) pm_wdt.wr32(kPmWdog, kPmPassword | (wdt_sec << 16));
        uint32_t temp = 0;
        bool hot;
        if (!property::pectin_mailbox_thermal_transition(call_property, avs_sample(), &g.thermal_throttled,
                                                        &temp, &hot)) continue;
        kpi_IOLockLock(g.lock);
        __atomic_store_n(&g.thermal_throttled, hot, __ATOMIC_RELEASE);
        const Rates cap = g.clocks.limits(hot);
        apply_locked(true, true, false);
        kpi_IOLockUnlock(g.lock);
        klog("[pectin:thermal] %u mC, ARM/V3D limits %u/%u MHz\n",
             temp, cap.arm / 1000000u, cap.v3d / 1000000u);
    }
}

}  // namespace

bool prepare() noexcept {
    if (g.ready) return true;
    g.lock = kpi_IOLockAlloc();
    if (!g.lock) return false;
    if (!g.reg.map(kVcMboxPhys, 0x1000u) || !g.dma.map(kMboxDmaPhys, 0x1000u)) {
        klog("[pectin:mailbox] failed to map VideoCore mailbox MMIO/DMA\n");
        kpi_IOLockFree(g.lock);
        g.lock = nullptr;
        return false;
    }
    g.ready = true;
    return true;
}

bool init() noexcept {
    if (g.initialized) return true;
    if (!prepare()) return false;

    static_assert(kClkArm == 3 && kClkCore == 4 && kClkV3d == 5 && kClkEmmc2 == 12);
    static_assert(kTagGetBoardRev == 0x10002 && kTagGetMinClockRate == 0x30007);
    static_assert(kTagGetMaxTemp == 0x3000a && kTagGetClockMeasured == 0x30047);
    const auto [arm_cur, arm_meas, v3d_cur, core_cur, emmc_cur, temp, max_temp, throttled] =
        property::pectin_mailbox_probe(call_property, &g.board_rev, &g.clocks.arm, &g.clocks.v3d, &g.core_max_hz);

    klog("[pectin:mailbox] BCM2712 rev=0x%x temp=%u.%u C (max=%u.%u C) throttled=0x%x\n",
              g.board_rev, temp / 1000u, (temp % 1000u) / 100u,
              max_temp / 1000u, (max_temp % 1000u) / 100u, throttled);
    klog("[pectin:mailbox] CLOCKS ARM=%u/%u MHz (meas=%u) V3D=%u/%u MHz CORE=%u/%u MHz EMMC2=%u MHz\n",
              arm_cur / 1000000u, g.clocks.arm.high / 1000000u, arm_meas / 1000000u,
              v3d_cur / 1000000u, g.clocks.v3d.high / 1000000u,
              core_cur / 1000000u, g.core_max_hz / 1000000u, emmc_cur / 1000000u);

    uint32_t req_arm_mhz = 0, req_v3d_mhz = 0;
    kpi_PE_parse_boot_argn("pi5_arm_mhz", &req_arm_mhz, sizeof(req_arm_mhz));
    kpi_PE_parse_boot_argn("pi5_v3d_mhz", &req_v3d_mhz, sizeof(req_v3d_mhz));

    kpi_IOLockLock(g.lock);
    g.clocks.start({req_arm_mhz, req_v3d_mhz});
    const Rates boot = apply_locked(true, true, false);
    kpi_IOLockUnlock(g.lock);
    udelay(2000u);
    klog("[pectin:clock] firmware acknowledged ARM/V3D %u/%u MHz\n",
         boot.arm / 1000000u, boot.v3d / 1000000u);
    klog("[pectin:mailbox] Starting thermal watchdog thread...\n");
    kpi_IOCreateThread(thermal_watchdog_thread, nullptr);
    g.initialized = true;
    (void)g.avs_tmon.map(0x107d542000ULL, 0x300u);
    cpu_dvfs_start();
    klog("[pectin:mailbox] Mailbox ready!\n");
    return true;
}

bool is_ready() noexcept { return g.ready; }

bool hevc_clocks_owned() noexcept {
    const bool is_bcm2712 = ((g.board_rev & (1u << 23)) != 0u) && (((g.board_rev >> 12) & 0xfu) == 4u);
    return g.ready && is_bcm2712 && __atomic_load_n(&g.hevc_claimed,__ATOMIC_ACQUIRE);
}
bool hevc_clocks_live() noexcept {
    return hevc_clocks_owned() && !__atomic_load_n(&g.thermal_throttled,__ATOMIC_ACQUIRE);
}
bool hevc_clocks_hold(uint32_t &version,volatile uint32_t *&mapping) noexcept {
    if (!g.ready) return false;
    // Serialize ownership with any generic setter already on the mailbox.
    kpi_IOLockLock(g.lock);
    const bool taken=g.hevc_claimed;
    __atomic_store_n(&g.hevc_claimed,true,__ATOMIC_RELEASE);
    kpi_IOLockUnlock(g.lock);
    MmioRegion regs;
    if (taken || !hevc_clocks_live() || !regs.map(hevc::codec_base,65536u)) return false;
    static_assert(kTagGetClockRate == 0x30002 && kTagGetMaxClockRate == 0x30004);
    static_assert(kTagGetTemperature == 0x30006 && kTagGetThrottled == 0x30046);
    static_assert(kTagGetGencmdResult == 0x30080 && kGencmdMaxString == 1024);
    const auto report = [](const property::DecoderClocks *r) noexcept {
        klog("[pectin:hevc] clock %u result=%u state=%u/%u/%u rate=%u/%u hz=%u\n", r->clock, r->result,
             r->initial, r->enabled, r->last, r->initial_rate, r->last_rate, r->measured);
    };
    if (!property::pectin_mailbox_decoder_clocks(&kChannel, &g.thermal_throttled, report)) return false;
    version=regs.rd32(hevc::version_offset);
    mapping=reinterpret_cast<volatile uint32_t *>(regs.raw());
    return true;
}

bool set_clock_state(uint32_t clk_id, uint32_t state) noexcept {
    return property::pectin_mailbox_clock(call_property, kTagSetClockState, clk_id, state, 0, nullptr);
}

bool set_clock_rate(uint32_t clk_id, uint32_t rate_hz, uint32_t skip_turbo,
                    uint32_t *actual_hz) noexcept {
    return property::pectin_mailbox_clock(call_property, kTagSetClockRate, clk_id, rate_hz, skip_turbo, actual_hz);
}

bool get_clock_rate(uint32_t clk_id, uint32_t *out_hz) noexcept {
    return property::pectin_mailbox_clock(call_property, kTagGetClockRate, clk_id, 0, 0, out_hz);
}

bool get_max_clock_rate(uint32_t clk_id, uint32_t *out_hz) noexcept {
    return property::pectin_mailbox_clock(call_property, kTagGetMaxClockRate, clk_id, 0, 0, out_hz);
}

bool get_clock_measured(uint32_t clk_id, uint32_t *out_hz) noexcept {
    return property::pectin_mailbox_clock(call_property, kTagGetClockMeasured, clk_id, 0, 0, out_hz);
}

bool get_temperature(uint32_t *out_millic) noexcept {
    return property::pectin_mailbox_temperature(call_property, avs_sample(), out_millic);
}

bool get_physical_wh(uint32_t *out_w, uint32_t *out_h) noexcept {
    return property::pectin_mailbox_property(call_property, 0x40003, 0, 0, out_w, out_h);
}

namespace {
FbAllocDiag g_fb_diag{};
}  // namespace

const FbAllocDiag &last_fb_alloc_diag() noexcept { return g_fb_diag; }

bool alloc_framebuffer(uint32_t width, uint32_t height, uint32_t depth,
                       FramebufferInfo &out, bool double_buffer) noexcept {
    if (!g.ready) return false;
    return property::pectin_mailbox_framebuffer(call_property, width, height, depth, double_buffer, &out, &g_fb_diag);
}

bool set_virtual_offset(uint32_t x, uint32_t y) noexcept {
    return property::pectin_mailbox_property(call_property, 0x48009, x, y);
}

bool wait_vsync() noexcept {
    return property::pectin_mailbox_property(call_property, 0x4800e, 0, 0);
}

bool blank_screen(bool blank) noexcept {
    return property::pectin_mailbox_property(call_property, 0x40002, blank, 0);
}

bool blank_screen_on_display(uint32_t index, bool blank) noexcept {
    if (!g.ready || index > 1) return false;
    platform::ScopedIoLock selection(g.lock);
    return property::pectin_mailbox_blank(call_property_locked, index, blank);
}

uint32_t get_num_displays() noexcept {
    if (!g.ready) return 1u;
    uint32_t count = 0u;
    return query_display_count(count) && count != 0u ? count : 1u;
}

bool query_display_count(uint32_t &count) noexcept {
    return property::pectin_mailbox_property(call_property, 0x40013, 0, 0, &count);
}

bool get_display_id(uint32_t index, uint32_t &id) noexcept {
    return property::pectin_mailbox_property(call_property, 0x40016, index, 0, &id);
}

bool get_display_settings(uint32_t index, DisplaySettings &settings) noexcept {
    return property::pectin_mailbox_display_settings(call_property, index, &settings);
}

bool set_display_num(uint32_t display_id) noexcept {
    return property::pectin_mailbox_property(call_property, 0x48013, display_id, 0);
}

bool get_edid_block(uint32_t block_num, uint8_t out_block[128]) noexcept {
    return property::pectin_mailbox_edid(call_property, block_num, out_block);
}

namespace {

/* BCM2712 HDMI DDC Broadcom STB I2C controllers (bcm2712.dtsi: brcm,brcmstb-i2c). */
constexpr uint32_t kBscRegCtlHi = monitor_controller::format;
using MonitorBus = bus_contract::Policy<0x80, 0x30, monitor_controller::done, monitor_controller::rejected>;

static_assert(MonitorBus::complete(0x43) && MonitorBus::complete(0x03) &&
              !MonitorBus::complete(0x47));
static_assert([] {
    for (unsigned port = 0; port < 2; ++port) {
        bus_contract::Resource r{};
        if (!bus_contract::lookup(port, r) || r.size < kBscRegCtlHi + sizeof(uint32_t))
            return false;
    }
    return true;
}());


/* One ml_io_map per DDC controller for the life of the kernel (read_ddc_edid used to map on
 * every call; the hot-plug monitor reads EDID and probes repeatedly). Only the display driver
 * touches these controllers: register_display() at boot, then its monitor thread. */
MmioRegion g_ddc[2]{};

bool ddc_region(uint32_t port, MmioRegion &out) noexcept {
    bus_contract::Resource range{};
    if (!bus_contract::lookup(port, range)) return false;
    if (!g_ddc[port].valid() && !g_ddc[port].map(range.base, range.size)) return false;
    out = g_ddc[port];
    return true;
}


uint8_t *g_full_edid[2];

/* edid holds the first two blocks. */
[[gnu::cold, clang::minsize]] void edid_read_more(const uint8_t *edid, uint32_t port, unsigned count, EdidMode &out) noexcept {
    MmioRegion bsc{};
    if (count <= 2u || port >= 2u || !ddc_region(port, bsc)) return;
    uint8_t *&full = g_full_edid[port];
    if (!full) full = static_cast<uint8_t *>(kpi_IOMallocData(::edid::max_blocks * ::edid::block_size));
    if (!full) return;
    mem_copy(full, edid, 2u * ::edid::block_size);
    static_assert(::edid::max_blocks == 4 && ::edid::block_size == 128);
    monitor_controller::Controller controller{bsc, now_usec, udelay};
    const auto bus = controller.callbacks();
    pectin_display_edid_more(&bus, port, count, full + 2u * ::edid::block_size, &out,
        [](uint32_t port, uint32_t n, uint8_t type, uint32_t st) noexcept {
            klog("[pectin:disp] DDC%u EDID block %u: %s type 0x%x st=0x%x\n",
                 port, n, type ? "ok" : "unreadable", type, st);
        });
}


[[gnu::cold, clang::minsize]] bool read_ddc_edid_mask(uint32_t port_mask, uint8_t out_edid[256], uint32_t *out_len,
                        uint32_t *out_port, uint32_t *out_attempts) noexcept {
    if (!out_edid || !out_len) return false;
    *out_len = 0u;
    if (out_attempts) *out_attempts = 0u;
    mem_zero(out_edid, 256u);

    // Keep mapping outside the Rust call. MmioRegion::map itself uses the I/O page adapter.
    MmioRegion bsc[2]{};
    monitor_controller::Controller first{bsc[0], now_usec, udelay};
    monitor_controller::Controller second{bsc[1], now_usec, udelay};
    const auto a = first.callbacks(), b = second.callbacks();
    const DdcDiscovery io{
        {
            (port_mask & 1u) && ddc_region(0, bsc[0]) ? &a : nullptr,
            (port_mask & 2u) && ddc_region(1, bsc[1]) ? &b : nullptr,
        },
        [](uint32_t ms) noexcept { kpi_IOSleep(ms); },
        [](uint32_t port, uint32_t attempt, bool changed) noexcept {
            klog(changed ? "[pectin:disp] DDC%u EDID changed during attempt %u\n"
                         : "[pectin:disp] DDC%u EDID confirmation failed on attempt %u\n",
                 port, attempt);
        },
        [](uint32_t port, uint32_t attempt, uint32_t limit, uint32_t len, uint64_t ms) noexcept {
            klog("[pectin:disp] DDC%u EDID probe succeeded on attempt %u/%u (%uB, %llu ms)\n",
                 port, attempt, limit, len, static_cast<unsigned long long>(ms));
        },
        [](uint32_t port, uint32_t attempts, uint32_t limit, uint64_t ms, const DdcFailure *f) noexcept {
            const auto *h = f->header;
            klog("[pectin:disp] DDC%u probe failed after %u/%u attempts (%llu ms): init_ctl=0x%x ctlhi=0x%x en=0x%x "
                 "rd_ok=%u st=0x%x hdr=%02x%02x%02x%02x %02x%02x%02x%02x\n",
                 port, attempts, limit, static_cast<unsigned long long>(ms), f->control, f->format,
                 f->enable, f->read ? 1u : 0u, f->status, h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        },
    };
    return pectin_display_discover(&io, out_edid, out_len, out_port, out_attempts);
}

} // namespace

bool read_ddc_edid(uint8_t out_edid[256], uint32_t *out_len, uint32_t *out_port,
                   uint32_t *out_attempts) noexcept {
    return read_ddc_edid_mask(3u, out_edid, out_len, out_port, out_attempts);
}

bool read_ddc_edid_on_port(uint32_t port, uint8_t out_edid[256], uint32_t *out_len,
                           uint32_t *out_attempts) noexcept {
    if (port >= 2u) return false;
    return read_ddc_edid_mask(1u << port, out_edid, out_len, nullptr, out_attempts);
}

bool scdc_write(uint32_t port, uint8_t reg, uint8_t val) noexcept {
    MmioRegion bsc{};
    if (!ddc_region(port, bsc)) return false;
    monitor_controller::Controller controller{bsc, now_usec, udelay};
    const auto bus = controller.callbacks();
    return monitor_controller::pectin_display_write_scdc(&bus, reg, val, nullptr);
}


DdcProbe probe_ddc(uint32_t port, uint8_t out_head[32], uint32_t *out_st) noexcept {
    if (out_st) *out_st = 0u;
    if (!out_head) return DdcProbe::kUnavailable;
    mem_zero(out_head, 32u);
    MmioRegion bsc{};
    if (!ddc_region(port, bsc)) return DdcProbe::kUnavailable;
    using monitor_controller::Reply;
    static_assert(static_cast<DdcProbe>(Reply::no_answer) == DdcProbe::kNoAnswer);
    static_assert(static_cast<DdcProbe>(Reply::edid) == DdcProbe::kEdid);
    static_assert(static_cast<DdcProbe>(Reply::not_edid) == DdcProbe::kNotEdid);
    static_assert(static_cast<DdcProbe>(Reply::unavailable) == DdcProbe::kUnavailable);
    monitor_controller::Controller controller{bsc, now_usec, udelay};
    const auto bus = controller.callbacks();
    return static_cast<DdcProbe>(monitor_controller::pectin_display_read_ddc(&bus, 0, nullptr, out_head, out_st));
}

const uint8_t *full_edid(uint32_t port) noexcept { return g_full_edid[port]; }

[[gnu::cold, clang::minsize]] bool parse_edid_full(const uint8_t *edid, uint32_t edid_len, EdidMode &out, uint32_t ddc_port) noexcept {
    mem_zero(&out, sizeof(out));
    EdidPreference preference{};
    if (!edid || edid_len < 128u || !pectin_display_edid_base(edid, &out, &preference)) return false;
    if (edid_len >= 256u) {
        pectin_display_edid_extension(edid + 128u, &out, true);
        const auto blocks = ::edid::pectin_display_block_count(edid[126], edid + 128u);
        edid_read_more(edid, ddc_port, blocks, out);
    }
    return pectin_display_edid_finish(edid, &out, &preference);
}

bool parse_edid_preferred_mode(const uint8_t edid[128], EdidMode &out) noexcept {
    return parse_edid_full(edid, 128u, out);
}

static void log_rtc_failure(bool write, uint32_t reg_id, uint32_t val, bool call_ok,
                            const uint32_t *req) noexcept {
    if (!write) {
        static uint32_t s_rtc_get_fail_logs = 0u;
        if (s_rtc_get_fail_logs < 8u) {
            ++s_rtc_get_fail_logs;
            klog("[pectin:rtc] get_rtc_reg(reg=%u) failed: call_ok=%u status=0x%08x tag=0x%08x "
                 "resp=0x%08x val0=0x%08x val1=0x%08x\n",
                 reg_id, call_ok ? 1u : 0u, req[1], req[2], req[4], req[5], req[6]);
        }
    } else {
        static uint32_t s_rtc_set_fail_logs = 0u;
        if (s_rtc_set_fail_logs < 8u) {
            ++s_rtc_set_fail_logs;
            klog("[pectin:rtc] set_rtc_reg(reg=%u, val=%u) failed: call_ok=%u status=0x%08x "
                 "tag=0x%08x resp=0x%08x val0=0x%08x val1=0x%08x\n",
                 reg_id, val, call_ok ? 1u : 0u, req[1], req[2], req[4], req[5], req[6]);
        }
    }
}

const rtc::Mailbox rtc_mailbox{&kChannel, log_rtc_failure};

bool get_board_mac(uint8_t out_mac[6]) noexcept {
    return get_board_mac(out_mac, nullptr);
}

bool get_board_mac(uint8_t out_mac[6], uint32_t *tag_response) noexcept {
    if (tag_response) *tag_response = 0u;
    if (!g.ready || !out_mac) return false;
    static_assert(kTagGetBoardMac == 0x10003);
    return property::pectin_mailbox_board_mac(call_property, out_mac, tag_response);
}

bool get_board_rev(uint32_t *out_rev) noexcept {
    if (!out_rev) return false;
    *out_rev = 0u;
    if (!g.ready) return false;
    if (g.board_rev != 0u) {
        *out_rev = g.board_rev;
        return true;
    }
    uint32_t rev = 0u;
    if (!property::pectin_mailbox_property(call_property, kTagGetBoardRev, 0, 0, &rev) || rev == 0u) return false;
    g.board_rev = rev;
    *out_rev = rev;
    return true;
}

bool get_board_serial(uint64_t *out_serial) noexcept {
    if (!out_serial) return false;
    *out_serial = 0u;
    if (!g.ready) return false;
    static_assert(kTagGetBoardSerial == 0x10004);
    *out_serial = property::pectin_mailbox_board_serial(call_property);
    return *out_serial != 0u;
}

bool get_otp_private_key(uint8_t out_key[32]) noexcept {
    if (!out_key) return false;
    mem_zero(out_key, 32u);
    if (!g.ready) return false;
    /* Read-only GET_PRIVATE_OTP (0x00030081): 16 words total (64 bytes), value buffer 40 bytes
     * {start_row=0, num_rows=8, 8 x 32-bit key words}. Blank on stock Pi 5 -> returns all zeros. */
    uint32_t req[16] = {
        64u, 0u, kTagGetPrivateOtp, 40u, 40u, 0u, 8u,
        0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u,
    };
    bool ok = false;
    if (g.lock) {
        kpi_IOLockLock(g.lock);
        ok = property::pectin_mailbox_exchange(call_property_locked, req, 16u);
        auto *dma = reinterpret_cast<volatile uint32_t *>(g.dma.raw());
        for (uint32_t i = 0; i < 16u; ++i) dma[i] = 0u;
        __asm__ volatile("dsb sy" ::: "memory");
        kpi_IOLockUnlock(g.lock);
    }
    bool valid = false;
    if (ok && (req[4] & 0x80000000u) != 0u && (req[4] & 0x7fffffffu) >= 40u &&
        req[5] == 0u && req[6] == 8u) {
        uint32_t acc = 0u;
        for (uint32_t i = 0; i < 8u; ++i) {
            const uint32_t w = req[7u + i];
            acc |= w;
            out_key[4u * i]      = static_cast<uint8_t>(w);
            out_key[4u * i + 1u] = static_cast<uint8_t>(w >> 8);
            out_key[4u * i + 2u] = static_cast<uint8_t>(w >> 16);
            out_key[4u * i + 3u] = static_cast<uint8_t>(w >> 24);
        }
        valid = (acc != 0u);
    }
    auto *v = reinterpret_cast<volatile uint32_t *>(req);
    for (uint32_t i = 0; i < 16u; ++i) v[i] = 0u;
    if (!valid) mem_zero(out_key, 32u);
    return valid;
}

const property::Channel *board_channel() noexcept { return &kChannel; }
const IoMapping *avs_mapping() noexcept { return &g.avs_tmon.mapping(); }

uint32_t restore_v3d_clock() noexcept {
    if (!g.ready) return 0;
    kpi_IOLockLock(g.lock);
    const uint32_t hz = apply_locked(false, true, false).v3d;
    kpi_IOLockUnlock(g.lock);
    return hz;
}

void query_telemetry(Telemetry &out) noexcept {
    property::pectin_mailbox_telemetry(call_property, g.ready, g.board_rev, g.clocks.arm.high,
                                       g.clocks.v3d.high, &out);
}

void set_target_clocks(uint32_t arm_mhz, uint32_t v3d_mhz,
                       uint32_t *actual_arm_mhz, uint32_t *actual_v3d_mhz) noexcept {
    Rates actual{};
    if (g.ready) {
        kpi_IOLockLock(g.lock);
        g.clocks.update({arm_mhz, v3d_mhz});
        actual = apply_locked(arm_mhz != 0, v3d_mhz != 0, true);
        kpi_IOLockUnlock(g.lock);
    }
    if (actual_arm_mhz) *actual_arm_mhz = actual.arm / 1000000u;
    if (actual_v3d_mhz) *actual_v3d_mhz = actual.v3d / 1000000u;
}

/* ===================== Cortex-A76 idle <-> boost governor =====================
 *
 * Clock: SET_CLOCK_RATE(ARM) through the property mailbox, as Linux's clk-raspberrypi does for
 * cpufreq on this board. The firmware owns the PLL change, the voltage (Pi 5 DVFS is always on,
 * "effectively mode 3") and its own over-temperature / under-voltage protection.
 *
 * Turbo: every request passes skip_turbo = 0, exactly as Linux's clk-raspberrypi does (it sends
 * disable_turbo = 0 in every SET_CLOCK_RATE and never uses SET_TURBO/GET_TURBO). The firmware
 * then ties its turbo state to the ARM request: the maximum turns turbo on, anything lower turns
 * it off and runs the ARM clock at the requested rate. With skip_turbo = 1 the turbo state is
 * left alone, and while it is on the ARM clock stays at the turbo rate: live, first governor boot,
 * "probe 1500 MHz: set=1 ack=2400 ... turbo=1". Turning turbo off may also lower the other
 * clocks the firmware groups with it ("disabling sets GPU clocks to minimum"). Linux's own
 * drivers then ask for the V3D and CORE rates they need; here the kext already owns V3D at
 * the current thermal-adjusted V3D target, so after each ARM change the
 * governor re-requests that V3D rate if the firmware moved it (dvfs_keep_v3d). CORE is never
 * written by the kext: the self-test checks it does not move, and otherwise stays off.
 * The rate the firmware acknowledges is what is recorded and published, never the request, and
 * GET_CLOCK_MEASURED is published next to it.
 *
 * Load: XNU's own per-processor idle accounting (processor_info PROCESSOR_CPU_LOAD_INFO, the
 * counters top/Activity Monitor show). The vma2 kernel has no CLPC/PMGR: there is no Apple
 * performance controller to feed, and macOS on arm64 publishes no CPU frequency (no
 * hw.cpufrequency, no "Processor Speed" in System Information). The governor's state is
 * therefore published as plain IORegistry properties on the platform expert (Pi5CPU*), read
 * from the firmware, never derived.
 *
 * Boot: 60 s at the boot clock (like the firmware's initial_turbo = 60), then a one-time
 * self-test at the lowest and highest level (firmware readback, a timed instruction loop and
 * the system counter against the SoC's 1 MHz timer). Any inconsistency turns the governor off
 * and restores the previous fixed clock. Boot-args: pi5_dvfs=0 (off), pi5_dvfs_ms (sampling
 * period, default 100), pi5_dvfs_up (up threshold %, default 50), pi5_dvfs_down (sampling
 * down factor, default 50), pi5_dvfs_pmic_s (rail telemetry period, default 30, 0 = off). */

namespace {

namespace dv = pectin::dvfs;

constexpr uint32_t kDvfsBootHoldMs  = 60000u;
constexpr uint32_t kDvfsMaxFailures = 20u;
constexpr uint32_t kDvfsSkipTurbo   = 0u;   /* as Linux: let the firmware follow with turbo */
constexpr int kProcessorCpuLoadInfo = 2;      /* PROCESSOR_CPU_LOAD_INFO */
constexpr uint32_t kCpuStateIdle    = 2u;     /* CPU_STATE_IDLE */

struct Dvfs {
    bool enabled;
    uint32_t sample_ms;
    dv::Table table;
    dv::Params params;
    dv::State st;
    uint32_t cur_hz;
    uint64_t transitions;
    uint64_t set_failures;
    uint32_t consecutive_failures;
    uint64_t v3d_restores;
    uint64_t tis_ns[dv::kMaxLevels];
    dv::Load load;
    uint32_t ncpu;
    uint64_t tick_ns;
    uint64_t prev_tis_ns;
    uint64_t pmic_uv, pmic_ua;
    bool pmic_ok;
    char state[48];
};

Dvfs gd{};
char g_tis_text[dv::kMaxLevels * 14u];
char g_pmic_text[kGencmdMaxString];

uint64_t now_nsec() noexcept {
    uint64_t abstime = 0, ns = 0;
    kpi_clock_get_uptime(&abstime);
    kpi_absolutetime_to_nanoseconds(abstime, &ns);
    return ns;
}

void set_state_text(const char *text) noexcept {
    uint32_t i = 0;
    for (; text[i] && i + 1u < sizeof(gd.state); ++i) gd.state[i] = text[i];
    gd.state[i] = '\0';
}

/* The ceiling the governor honours: pi5_arm_mhz / SET_CLOCKS, then the existing thermal guard. */
uint32_t dvfs_ceiling_hz() noexcept {
    return __atomic_load_n(&g.arm_ceiling, __ATOMIC_ACQUIRE);
}

bool read_idle_ticks(uint32_t cpu, uint32_t *out) noexcept {
    void *proc = kpi_cpu_to_processor(static_cast<int>(cpu));
    if (!proc) return false;
    uint32_t info[4] = {0u, 0u, 0u, 0u};
    uint32_t count = 4u;
    void *host = nullptr;
    if (kpi_processor_info(proc, kProcessorCpuLoadInfo, &host, info, &count) != 0 || count < 4u)
        return false;
    *out = info[kCpuStateIdle];
    return true;
}

/* Busiest CPU of the window since the previous call, permille. A CPU whose counters cannot
 * be read counts as fully busy: a failed reading must never lower the clock. */
uint32_t sample_busiest(uint64_t now_ns) noexcept {
    uint32_t idle[dv::kMaxCpus]{};
    uint32_t valid = 0;
    for (uint32_t cpu = 0; cpu < gd.ncpu; ++cpu) {
        if (read_idle_ticks(cpu, &idle[cpu])) valid |= 1u << cpu;
    }
    return dv::pectin_dvfs_sample(&gd.load, now_ns, gd.tick_ns, idle, valid, gd.ncpu);
}

void account_time(uint64_t now_ns) noexcept {
    dv::pectin_dvfs_account(gd.tis_ns, &gd.prev_tis_ns, gd.st.idx, gd.table.count, now_ns);
}

/* One ARM clock request. Records what the firmware acknowledged (never the request). A call
 * the firmware did not honour (no answer, or a clock left above the request) counts as a
 * failure; dvfs_give_up() follows after kDvfsMaxFailures in a row, so a refused level is not
 * re-requested forever. */
bool dvfs_set_hz(uint32_t hz, uint32_t skip_turbo, uint32_t *ack_out, bool release = false) noexcept {
    kpi_IOLockLock(g.lock);
    // The sample may predate a thermal event or a lower user ceiling.
    const uint32_t ceiling = g.clocks.limits(clock_limited()).arm;
    if (release || (ceiling && hz > ceiling)) hz = ceiling;
    const uint32_t ack = hz ? clock_locked<kClkArm>(hz, skip_turbo) : 0;
    if (release) __atomic_store_n(&g.arm_governed, false, __ATOMIC_RELEASE);
    kpi_IOLockUnlock(g.lock);
    const bool called = ack != 0;
    if (ack_out) *ack_out = called ? ack : 0u;
    const auto reply = dv::pectin_dvfs_arm_reply(&gd.table, hz, ack, gd.cur_hz,
                                                 gd.set_failures, gd.consecutive_failures);
    if (called) {
        if (reply.changed) ++gd.transitions;
        __atomic_store_n(&gd.cur_hz, ack, __ATOMIC_RELEASE);
        gd.st.idx = reply.index;
    }
    gd.set_failures = reply.failures;
    gd.consecutive_failures = reply.consecutive;
    if (reply.log_failure)
        klog("[pectin:clock] SET_CLOCK_RATE(ARM, %u MHz) not honoured: call=%u ack=%u MHz\n",
             hz / 1000000u, called ? 1u : 0u, ack / 1000000u);
    return reply.accepted;
}

// A change of ARM turbo state can move V3D as well. Reconcile with the
// current policy, including any requests arriving since the ARM change.
bool dvfs_keep_v3d(uint32_t *fw_hz_out) noexcept {
    kpi_IOLockLock(g.lock);
    const uint32_t want = g.clocks.limits(clock_limited()).v3d;
    const uint32_t cur = clock_locked<kClkV3d>(0);
    const auto check = dv::pectin_dvfs_check_v3d(want, cur);
    const bool restore = check.restore;
    const uint32_t ack = restore ? clock_locked<kClkV3d>(want) : cur;
    kpi_IOLockUnlock(g.lock);
    if (fw_hz_out) *fw_hz_out = cur;
    if (!restore) return check.satisfied;
    ++gd.v3d_restores;
    if (gd.v3d_restores <= 4u)
        klog("[pectin:clock] V3D was %u MHz after the ARM change; requested %u MHz -> %u MHz\n",
             cur / 1000000u, want / 1000000u, ack / 1000000u);
    return dv::pectin_dvfs_check_v3d(want, ack).exact;
}

/* All rail voltages and currents from the PMIC ADC ("vcgencmd pmic_read_adc"). This holds
 * the mailbox for the firmware's PMIC reads, so it runs rarely (pi5_dvfs_pmic_s, default 30 s,
 * 0 = never) and the first call logs how long it took. */
uint32_t g_pmic_period_s = 30u;
void report_pmic(uint64_t start, uint32_t status) noexcept {
    static bool logged = false;
    if (logged) return;
    logged = true;
    klog("[pectin:clock] pmic_read_adc: %s in %llu us (status %u)\n", status == 0 ? "ok" : "unavailable",
         (now_nsec() - start) / 1000u, status);
}

void rail_value(OSDictionary *rail, const char *name, uint64_t value) noexcept {
    if (auto *number = kpi_OSNumber_withNumber(value, 64u)) {
        kpi_OSDictionary_setObject(rail, name, number);
        kpi_OSObject_release(number);
    }
}

// One dictionary per firmware reply. Never pair channels from different
// samples or retain a previous rail when a channel disappears.
void sample_rails() noexcept {
    if (!g_pmic_period_s) return;
    pmic::Rail rails[pmic::kRailCount];
    static_assert(kTagGetGencmdResult == 0x30080 && kGencmdMaxString == 1024 && kMboxDmaBytes == 4096);
    pmic::pectin_pmic_sample(&kChannel, g_pmic_text, rails, now_nsec(), report_pmic);
    const auto &core = rails[0]; // VDD_CORE
    const bool paired = core.paired;
    constexpr auto count = pmic::kRailCount;
    if (paired) {
        __atomic_store_n(&gd.pmic_uv, core.uv, __ATOMIC_RELAXED);
        __atomic_store_n(&gd.pmic_ua, core.ua, __ATOMIC_RELAXED);
    }
    __atomic_store_n(&gd.pmic_ok, paired, __ATOMIC_RELEASE);

    IOService *pe = kpi_IOService_getPlatform();
    if (!pe) return;
    if (paired) {
        kpi_IORegistryEntry_setPropU64(pe, "Pi5CoreRailMicrovolts", core.uv, 64u);
        kpi_IORegistryEntry_setPropU64(pe, "Pi5CoreRailMicroamps", core.ua, 64u);
    }
    kpi_IORegistryEntry_setPropBool(pe, "Pi5CoreRailValid", paired);

    auto *sample = kpi_OSDictionary_withCapacity(count);
    if (!sample) return;
    for (const auto &r : rails) {
        const char *name = r.name;
        if (!name) continue;
        auto *rail = kpi_OSDictionary_withCapacity(3u);
        if (!rail) continue;
        if (r.voltage) rail_value(rail, "Microvolts", r.uv);
        if (r.current) rail_value(rail, "Microamps", r.ua);
        if (r.paired) rail_value(rail, "Microwatts", r.power);
        kpi_OSDictionary_setObject(sample, name, reinterpret_cast<OSObject *>(rail));
        kpi_OSObject_release(reinterpret_cast<OSObject *>(rail));
    }
    kpi_IORegistryEntry_setPropObj(pe, "Pi5PowerRails", reinterpret_cast<OSObject *>(sample));
    kpi_OSObject_release(reinterpret_cast<OSObject *>(sample));
}

void dvfs_publish() noexcept {
    IOService *pe = kpi_IOService_getPlatform();
    if (!pe) return;
    uint32_t meas = 0u;
    get_clock_measured(kClkArm, &meas);
    kpi_IORegistryEntry_setPropStr(pe, "Pi5CPUDVFS", gd.state);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUFrequencyHz",
                                   __atomic_load_n(&gd.cur_hz, __ATOMIC_ACQUIRE), 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUMeasuredFrequencyHz", meas, 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUFrequencyMinHz", g.clocks.arm.low, 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUFrequencyMaxHz", g.clocks.arm.high, 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUFrequencyCeilingHz", dvfs_ceiling_hz(), 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUFrequencyTransitions", gd.transitions, 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUDVFSSetFailures", gd.set_failures, 64u);
    kpi_IORegistryEntry_setPropU64(pe, "Pi5CPUDVFSV3DRestores", gd.v3d_restores, 64u);
    (void)dv::format_time_in_state(gd.table, gd.tis_ns, g_tis_text, sizeof(g_tis_text));
    kpi_IORegistryEntry_setPropStr(pe, "Pi5CPUTimeInStateSeconds", g_tis_text);
}

void dvfs_summary() noexcept {
    uint32_t meas = 0u, temp = 0u;
    get_clock_measured(kClkArm, &meas);
    get_temperature(&temp);
    const dv::Readings sample{gd.pmic_uv, gd.pmic_ua, gd.cur_hz, meas, temp, gd.pmic_ok};
    const auto report = [](const dv::Summary *s, const char *times) noexcept {
        klog("[pectin:clock] %s arm=%u MHz meas=%u MHz busiest-cpu load avg=%llu.%llu%% peak=%u.%u%% "
             "transitions=%llu set-failures=%llu v3d-restores=%llu die=%u.%u C core=%llu uV %llu uA "
             "tis[s] %s\n",
             gd.state, s->arm_mhz, s->measured_mhz, s->average, s->average_tenth,
             s->peak, s->peak_tenth, gd.transitions, gd.set_failures, gd.v3d_restores,
             s->degrees, s->degree_tenth, s->core_uv, s->core_ua, times);
    };
    dv::pectin_dvfs_summary(&gd.table, &gd.load, gd.tis_ns, &sample, g_tis_text, report);
}

/* Governor off (self-test or repeated mailbox failures): back to the fixed clock. */
void dvfs_give_up(const char *why) noexcept {
    gd.enabled = false;
    // Transfer ownership as part of the final governor write. Until then
    // external ARM requests only change the ceiling.
    dvfs_set_hz(dvfs_ceiling_hz(), 0u, nullptr, true);
    (void)dvfs_keep_v3d(nullptr);
    set_state_text("off (self-test or mailbox failure)");
    klog("[pectin:clock] governor off: %s; ARM back at %u MHz\n", why, gd.cur_hz / 1000000u);
}

void cpu_dvfs_thread(void *) {
    /* cpu_dvfs_thread starts from the boot-set ceiling */
    kpi_IOSleep(kDvfsBootHoldMs);

    uint64_t now = now_nsec();
    gd.prev_tis_ns = now;
    if (gd.enabled) {
        kpi_IOLockLock(g.lock);
        __atomic_store_n(&g.arm_governed, true, __ATOMIC_RELEASE);
        kpi_IOLockUnlock(g.lock);
    }
    if (gd.enabled) {
        set_state_text("ondemand");
        klog("[pectin:clock] governor on: %u levels %u..%u MHz, sample %u ms, up %u%%, target %u%%, "
             "down factor %u, skip_turbo=%u\n", gd.table.count, gd.table.hz[0] / 1000000u,
             gd.table.hz[gd.table.count - 1u] / 1000000u, gd.sample_ms,
             gd.params.up_permille / 10u, gd.params.target_permille / 10u,
             gd.params.down_factor, kDvfsSkipTurbo);
    }
    sample_rails();

    now = now_nsec();
    gd.load.prev_sample_ns = now;
    for (uint32_t c = 0; c < gd.ncpu; ++c) (void)read_idle_ticks(c, &gd.load.prev_idle[c]);
    auto reports = dv::pectin_dvfs_reporting(now, g_pmic_period_s, gd.enabled, gd.sample_ms, gd.st.rate_mult);

    for (;;) {
        kpi_IOSleep(reports.sleep_ms);
        now = now_nsec();
        account_time(now);

        if (gd.enabled) {
            const uint32_t busiest = sample_busiest(now);
            const uint32_t next = dv::evaluate(gd.table, gd.params, gd.st, busiest,
                                               dvfs_ceiling_hz());
            if (next != gd.st.idx) {
                dvfs_set_hz(gd.table.hz[next], kDvfsSkipTurbo, nullptr);
                (void)dvfs_keep_v3d(nullptr);
            }
            if (gd.consecutive_failures >= kDvfsMaxFailures)
                dvfs_give_up("SET_CLOCK_RATE kept failing");
        }
        dv::pectin_dvfs_tick(&reports, now, gd.enabled, gd.sample_ms, gd.st.rate_mult);
        if (reports.sample_rails) sample_rails();
        if (reports.publish) dvfs_publish();
        if (reports.summarize) dvfs_summary();
    }
}

}  // namespace

void cpu_dvfs_start() noexcept {
    setup_mbox_irq();
    uint32_t on = 1u, ms = dv::kDefaultSampleMs, up = dv::kDefaultUpPermille / 10u;
    uint32_t down = dv::kDefaultDownFactor;
    kpi_PE_parse_boot_argn("pi5_dvfs", &on, sizeof(on));
    kpi_PE_parse_boot_argn("pi5_dvfs_ms", &ms, sizeof(ms));
    kpi_PE_parse_boot_argn("pi5_dvfs_up", &up, sizeof(up));
    kpi_PE_parse_boot_argn("pi5_dvfs_down", &down, sizeof(down));
    kpi_PE_parse_boot_argn("pi5_dvfs_pmic_s", &g_pmic_period_s, sizeof(g_pmic_period_s));
    uint32_t cur = 0u;
    get_clock_rate(kClkArm, &cur);
    const int hz = kpi_hz;
    const auto config = dv::pectin_dvfs_start(&gd.table, {on, ms, up, down, g_pmic_period_s,
        g.clocks.arm.low, g.clocks.arm.high, cur, hz, kpi_ml_get_cpu_count()});
    gd.sample_ms = config.sample_ms;
    gd.params = config.params;
    gd.st = config.state;
    gd.cur_hz = cur;
    gd.tick_ns = config.tick_ns;
    gd.ncpu = config.cpus;
    g_pmic_period_s = config.pmic_s;
    gd.enabled = config.status == dv::Status::Enabled;
    const char *why = nullptr;
    switch (config.status) {
        case dv::Status::Enabled: break;
        case dv::Status::Disabled: why = "pi5_dvfs=0"; break;
        case dv::Status::NoRange: why = "firmware reported no ARM clock range"; break;
        case dv::Status::NoTicks: why = "kernel hz unavailable"; break;
    }
    static_assert(kpi::kSlotConfigureReport < kpi::kVtableSlotsIOService &&
                  kpi::kSlotUpdateReport < kpi::kVtableSlotsIOService &&
                  kpi::kSlotConfigureReport != kpi::kSlotUpdateReport);
    static_assert(uint32_t(kIOReturnUnsupported) == 0xe00002c7 && kIOReturnSuccess == 0);
    if (gd.enabled && !cpu_report::pectin_cpu_report_start(
            &gd.table, cur, &kpi_gMetaClass_IOService, kpi_vtable_IOService, kpi::kVtableSlotsIOService,
            kpi::kSlotConfigureReport, kpi::kSlotUpdateReport))
        klog("[pectin:clock] CPU residency reporting unavailable\n");
    set_state_text(gd.enabled ? "starting (boot clock for 60 s)" : "off");
    klog("[pectin:clock] ARM %u..%u MHz, %u CPUs, hz=%d: governor %s%s%s\n",
         g.clocks.arm.low / 1000000u, g.clocks.arm.high / 1000000u, gd.ncpu, hz,
         gd.enabled ? "starts after the 60 s boot hold" : "off", why ? " - " : "", why ? why : "");
    if (!gd.enabled && on == 0u) set_state_text("off (pi5_dvfs=0)");
    kpi_IOCreateThread(cpu_dvfs_thread, nullptr);
}

void cpu_dvfs_status(CpuDvfsStatus &out) noexcept {
    out.governed = __atomic_load_n(&g.arm_governed, __ATOMIC_ACQUIRE);
    out.cur_hz = __atomic_load_n(&gd.cur_hz, __ATOMIC_ACQUIRE);
    out.min_hz = g.clocks.arm.low;
    out.max_hz = g.clocks.arm.high;
    out.ceiling_hz = dvfs_ceiling_hz();
    out.transitions = gd.transitions;
}

bool latest_pmic(uint64_t *out_uv, uint64_t *out_ua) noexcept {
    if (!__atomic_load_n(&gd.pmic_ok, __ATOMIC_ACQUIRE)) return false;
    if (out_uv) *out_uv = __atomic_load_n(&gd.pmic_uv, __ATOMIC_RELAXED);
    if (out_ua) *out_ua = __atomic_load_n(&gd.pmic_ua, __ATOMIC_RELAXED);
    return true;
}

}  // namespace pectin::mbox
