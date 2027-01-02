/* Ultra-High-Speed BCM2712 SDHCI v3.0 (0x1000fff000) driver &
 * IOBlockStorageDevice service for macOS 27.2.1 on Raspberry Pi 5.
 *
 * Features:
 *   - Clean hardware microSD VCC power-cycle via gio_aon[4] (safe warm reboots from 1.8V)
 *   - BCM2712 Delay-Line PHY unlock via SDIO_CFG (+0x400: MAX_50MHZ_MODE + SD_PIN_SEL)
 *   - Full SD 3.01 UHS-I 1.8V signaling handshake (ACMD41 S18R/XPC + CMD11 + gio_aon[3])
 *   - UHS-I SDR104 (200 MHz) / SDR50 (100 MHz) / DDR50 / High-Speed (50 MHz) auto-negotiation
 *     with 800 mA / 400 mA current limit selection + Hardware CMD19 Sampling Clock Tuning
 *   - Zero-CPU-overhead 64-bit ADMA2 Scatter-Gather Direct DMA (512 KiB bursts + Auto-CMD23)
 *   - Automatic CRC/GPT verification + graceful speed/PIO fallback if any card declines UHS
 */

#include "sdhci_bcm2712.hpp"
#include "../../../crates/driver-sdhci/native/transfer.hpp"
#include "../../../crates/driver-sdhci/native/bus.hpp"
#include "../../../crates/driver-sdhci/native/command.hpp"
#include "../../../crates/driver-sdhci/native/card_layout.hpp"
#include "../../../crates/driver-sdhci/native/io.hpp"
#include "../../../crates/driver-sdhci/native/retry.hpp"
#include "../../../crates/driver-sdhci/native/start.hpp"
#include "../../../crates/driver-sdhci/native/identity.hpp"
#include "boot_device.hpp"
#include "act_led.hpp"
#include "aon_gpio.hpp"
#include "nvstore_ean.hpp"
#include "platform.hpp"
#include "storage_props.hpp"
#include "vma2_kpi.hpp"
#include "request.hpp"
#include "vc_mailbox.hpp"

namespace pectin::sdhci {

namespace {

inline constexpr uint64_t kSdhciPhys       = 0x1000fff000ULL;
inline constexpr uint64_t kGioAonPhys      = aon_gpio::kPhys;
inline constexpr uint64_t kBlockSize = card::sector;
inline constexpr size_t   kDmaBufBytes = card::dmaBytes;
inline constexpr uint32_t kMaxAdmaDescs    = 128u;

/* SDHCI v3.0 standard register offsets */
inline constexpr uint32_t kRegSdmaArg2   = 0x00u;  /* Auto-CMD23 block count in ADMA2 mode */
inline constexpr uint32_t kRegHostCtl1   = 0x28u;
inline constexpr uint32_t kRegClockCtl   = 0x2Cu;
inline constexpr uint32_t kRegIntStsEn   = 0x34u;
inline constexpr uint32_t kRegIntSigEn   = 0x38u;
inline constexpr uint32_t kRegAutoCmdErr = 0x3Cu;
inline constexpr uint32_t kRegHostCtl2_16= 0x3Eu;  /* 16-bit Host Control 2 */
inline constexpr uint32_t kRegCap0       = 0x40u;
inline constexpr uint32_t kRegCap1       = 0x44u;
inline constexpr uint32_t kRegAdmaErr    = 0x54u;
inline constexpr uint32_t kRegAdmaAddrLo = 0x58u;
inline constexpr uint32_t kRegAdmaAddrHi = 0x5Cu;

/* BCM2712 SDIO_CFG register block (at kSdhciPhys + 0x400) */
inline constexpr uint32_t kCfgBase           = 0x400u;
inline constexpr uint32_t kCfgSdPinSel       = kCfgBase + 0x044u;
inline constexpr uint32_t kCfgCqCapability   = kCfgBase + 0x04Cu;
inline constexpr uint32_t kCfgMax50MhzMode   = kCfgBase + 0x1ACu;

/* BCM2712 Always-On GPIO (gio_aon @ 0x107d517c00)
 * bcm2712-rpi-5-b.dts:
 *   pin 3: sd_io_1v8_reg (0 = 3.3V, 1 = 1.8V)
 *   pin 4: sd_vcc_reg    (0 = OFF,  1 = 3.3V ON) */
inline constexpr uint32_t kGioData  = aon_gpio::kData;
inline constexpr uint32_t kGioIoDir = aon_gpio::kIoDir;
inline constexpr uint32_t kPinIo1v8 = (1u << 3);
inline constexpr uint32_t kPinVccEn = (1u << 4);
/*   pin 5: SD_CDET_N (cd-gpios = <&gio_aon 5 GPIO_ACTIVE_LOW>): 0 = card inserted */
inline constexpr uint32_t kPinCdetN = (1u << 5);

/* BCM2712 AON pin controller (pinctrl_aon @ 0x107d510700, 0x20 bytes). The Pi 5 DT gives sdio1
 * pinctrl-0 = <&emmc_aon_cd_pins>: aon_gpio5, function "sd_card_g", bias-pull-up. SD_CDET_N is an
 * open switch to GND, so without that pull-up an empty slot floats low and both the GPIO and the
 * controller's own CD input (routed through sd_card_g) read "card inserted".
 * Field layout from Linux drivers/pinctrl/bcm/pinctrl-bcm2712.c, AGPIO_REGS(n, mux_reg, mux_bit,
 * pad_reg, pad_bit): mux = 4-bit field at word mux_reg, bit 4*mux_bit; pull = 2-bit field at word
 * pad_reg, bit 2*pad_bit (0 none, 1 down, 2 up); fsel = 1 + index in the pin's function list.
 *   C0/C1 (brcm,bcm2712c0-aon-pinctrl): AGPIO_REGS(5, 3, 5, 7, 0),  sd_card_g = fsel 6
 *   D0    (brcm,bcm2712d0-aon-pinctrl): AGPIO_REGS(5, 3, 5, 5, 14), sd_card_g = fsel 4 */
inline constexpr uint64_t kPinctrlAonPhys = 0x107d510700ULL;
inline constexpr uint32_t kAon5MuxWord    = 3u;
inline constexpr uint32_t kAon5MuxShift   = 20u;
inline constexpr uint32_t kPullUp         = 2u;
struct AonCdLayout { const char *name; uint32_t pull_word, pull_shift, fsel_sd_card_g; };
inline constexpr AonCdLayout kAonCdC0 = {"C0", 7u, 0u, 6u};
inline constexpr AonCdLayout kAonCdD0 = {"D0", 5u, 28u, 4u};

/* SDHCI PRESENT_STATE (0x24) card-detect bits (SD Host Controller Spec 3.00, 2.2.9) */
inline constexpr uint32_t kPsCardInserted = (1u << 16);
inline constexpr uint32_t kPsCardStable   = (1u << 17);
inline constexpr uint32_t kPsCdPinLevel   = (1u << 18);

/* SD Physical Layer Spec 4.2.3: the card must finish ACMD41 initialization within 1 s. */
inline constexpr uint64_t kAcmd41TimeoutUs   = 1000000ULL;
/* Whole-pass budget (power cycle .. bus speed switch); every step inside is bounded on its own,
 * this caps the sum so a misbehaving card can never hold up the boot for more than this. */
inline constexpr uint64_t kInitPassBudgetUs  = 4000000ULL;
inline constexpr uint64_t kDataTimeoutUs     = 3000000ULL; /* one 512 KiB transfer, slowest cards */

/* Time-based deadline on the ARM generic timer (CNTVCT_EL0), so every wait below is bounded in
 * real time, not in loop iterations whose cost depends on MMIO latency. */
struct Deadline {
    uint64_t end;
    explicit Deadline(uint64_t us) noexcept {
        uint64_t freq = 0, now = 0;
        __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(freq));
        if (freq == 0u) freq = 54000000ULL;
        __asm__ volatile("isb\nmrs %0, cntvct_el0" : "=r"(now));
        end = now + (us * freq + 999999ULL) / 1000000ULL;
    }
    static bool reached(uint64_t end) noexcept {
        uint64_t now = 0;
        __asm__ volatile("isb\nmrs %0, cntvct_el0" : "=r"(now));
        return static_cast<int64_t>(now - end) >= 0;
    }
    bool expired() const noexcept { return reached(end); }
};

/* SDHCI Host Control 2 (16-bit @ 0x3E) bits */
inline constexpr uint16_t kHc2Sig1v8    = 0x0008u;

/* SDHCI command response flags (placed in upper 16 bits of command::issue) */
inline constexpr uint32_t kRespNone    = 0x00u;
inline constexpr uint32_t kResp136     = 0x01u | 0x08u;          /* R2 */
inline constexpr uint32_t kResp48      = 0x02u | 0x08u | 0x10u;  /* R1/R6/R7 */
inline constexpr uint32_t kResp48NoCrc = 0x02u;                  /* R3 (ACMD41) */
inline constexpr uint32_t kResp48Busy  = 0x03u | 0x08u | 0x10u;  /* R1b */

/* Object layout: 0x200 bytes total (base IOBlockStorageDevice <= 0x100 bytes).
 * Each published card instance carries a monotonic generation ID at kCardGenOffset so stale
 * callbacks on a terminated IOBlockStorageDevice never touch a newly inserted card. */
inline constexpr uint32_t kInstanceSize  = 0x200u;
inline constexpr uint32_t kCardGenOffset = 0x1F0u;

/* A terminated service can outlive its card. Its getters retain strings in the same instance. */
struct CardIdentity {
    char name[6];
    char revision[4];
    char transport[48];
};
inline constexpr size_t kCardIdentityOffset = kCardGenOffset - sizeof(CardIdentity);
static_assert(kCardIdentityOffset >= 0x100u);

struct Controller {
    MmioRegion mmio;
    MmioRegion gio_aon;
    MmioRegion pinctrl_aon;
    IOLock *lock;

    /* Physically-backed DMA descriptor ring + 512 KiB data buffer */
    IOBufferMemoryDescriptor *desc_md;
    Descriptor *desc_va;
    uint64_t desc_pa;

    IOBufferMemoryDescriptor *dma_md;
    uint8_t *bounce;
    card::Capacity capacity;
    Segment dma_segs[kMaxAdmaDescs];
    uint32_t dma_seg_count;

    uint64_t block_count;
    uint64_t capacity_bytes;
    uint32_t base_clock_hz;
    uint32_t active_mhz;
    uint32_t speed_limit; /* MHz after a step down, 0 for the fastest the card offers */
    bus::Health health;
    bool recovering;      /* setting the card up again; its own reads are not counted */
    uint32_t rca;
    uint32_t cid[4];   /* CMD2 R2 response words (CID[127:8] as SDHCI RESP[119:0]) */
    uint8_t scr[8];    /* ACMD51 64-bit SCR register */
    uint8_t speed_class; /* ACMD13 SD Status byte 8 (1=C2, 2=C4, 3=C6, 4=C10) */
    bool has_scr;
    uint32_t next_gen;
    uint32_t active_gen;
    void *active_svc;
    IOService *sdxc_ctrl; /* AppleSDXC subclass (System Information -> Card Reader) */
    IOService *sdxc_slot; /* unregistered AppleSDXCSlot child */
    bool sdhc;
    bool uhs_1v8;
    bool use_adma2;
    bool has_cmd23;
    bool read_only;
    bool online;
    bool ejected;
    bool hw_ready;
    bool cd_pulled_up;
    bool cd_enabled;
    bool is_root_card;
    bool publish_deferred;
    bool root_resolved;
    bool monitor_started;
    bool irq_enabled;
    bool cd_pending;
    uint32_t wait_mask;
    uint32_t wait_chan;
    uint32_t cd_chan;
    IOSimpleLock *irq_lock;
    IOService *irq_nub;
    const char *mode_name;
};

Controller g_ctl{};
CustomMetaClass g_meta{};
CustomMetaClass g_sdxc_meta{};
CustomMetaClass g_slot_meta{};
uint64_t *g_vptr = nullptr;
uint64_t *g_sdxc_vptr = nullptr;
uint64_t *g_slot_vptr = nullptr;
bool g_meta_ready = false;
bool g_reader_ready = false;

const OSMetaClass *sdxc_getMetaClass(const void *) noexcept { return g_sdxc_meta.as_meta(); }
const OSMetaClass *slot_getMetaClass(const void *) noexcept { return g_slot_meta.as_meta(); }
void update_slot_card_properties(bool present) noexcept;

inline uint32_t *instance_gen_ref(void *self) noexcept {
    return reinterpret_cast<uint32_t *>(static_cast<uint8_t *>(self) + kCardGenOffset);
}

inline CardIdentity &instance_identity(void *self) noexcept {
    return *reinterpret_cast<CardIdentity *>(static_cast<uint8_t *>(self) + kCardIdentityOffset);
}

inline bool is_active_instance(const void *self) noexcept {
    if (!self) return false;
    const uint32_t inst_gen = __atomic_load_n(
        reinterpret_cast<const uint32_t *>(static_cast<const uint8_t *>(self) + kCardGenOffset),
        __ATOMIC_ACQUIRE);
    const uint32_t cur_gen = __atomic_load_n(&g_ctl.active_gen, __ATOMIC_ACQUIRE);
    return (inst_gen != 0u) && (inst_gen == cur_gen);
}

/* Fast single-sample GPIO card-detect helpers (valid once configure_cd_pin() succeeded). */
inline bool card_physically_present_fast() noexcept {
    if (!g_ctl.gio_aon.valid() || !g_ctl.cd_pulled_up) return false;
    if ((g_ctl.gio_aon.rd32(kGioIoDir) & kPinCdetN) == 0u) return false;
    return (g_ctl.gio_aon.rd32(kGioData) & kPinCdetN) == 0u;
}

inline bool card_physically_absent_fast() noexcept {
    if (!g_ctl.gio_aon.valid() || !g_ctl.cd_pulled_up) return false;
    if ((g_ctl.gio_aon.rd32(kGioIoDir) & kPinCdetN) == 0u) return false;
    return (g_ctl.gio_aon.rd32(kGioData) & kPinCdetN) != 0u;
}

/* =========================================================================
 * Low-level BCM2712 GPIO / PHY / Clock / Command Helpers
 * ========================================================================= */
void gio_set_sd_rails(bool vcc_on, bool io_1v8) noexcept {
    if (!g_ctl.gio_aon.valid()) return;
    /* Configure pins 3 and 4 as outputs (IODIR bit = 0 means output on brcmstb-gpio) */
    constexpr uint32_t rails = kPinIo1v8 | kPinVccEn;
    aon_gpio::modify(g_ctl.gio_aon, kGioIoDir, rails, 0u);
    aon_gpio::modify(g_ctl.gio_aon, kGioData, rails, (io_1v8 ? kPinIo1v8 : 0u) | (vcc_on ? kPinVccEn : 0u));
}

void cfg_init_2712(uint32_t base_mhz) noexcept {
    /* Unlock BCM2712 Delay-Line PHY for clocks > 50 MHz (SDR50 / SDR104 200 MHz!) */
    uint32_t m50 = g_ctl.mmio.rd32(kCfgMax50MhzMode);
    m50 &= ~1u;
    m50 |= (1u << 31);
    g_ctl.mmio.wr32(kCfgMax50MhzMode, m50);

    /* Select SD pin timing (not eMMC) */
    uint32_t psel = g_ctl.mmio.rd32(kCfgSdPinSel);
    psel = (psel & ~3u) | 2u;
    g_ctl.mmio.wr32(kCfgSdPinSel, psel);

    /* Program CQ timer frequency */
    g_ctl.mmio.wr32(kCfgCqCapability, (3u << 12) | (base_mhz ? base_mhz : 200u));
}

bool reset_lines(uint32_t mask) noexcept {
    const uint32_t reg = g_ctl.mmio.rd32(kRegClockCtl);
    g_ctl.mmio.wr32(kRegClockCtl, (reg & 0x00FFFFFFu) | ((mask & 0x07u) << 24));
    const Deadline dl(200000ULL);
    for (;;) {
        if (((g_ctl.mmio.rd32(kRegClockCtl) >> 24) & mask) == 0u) return true;
        if (dl.expired()) break;
        udelay(2u);
    }
    klog("[pectin:sd] software reset 0x%x timed out (CLKCTL=0x%08x)\n", mask,
         g_ctl.mmio.rd32(kRegClockCtl));
    return false;
}

void gate_clock() noexcept {
    /* Keep timeout counter at max (0x0E) while gating SD clock off */
    g_ctl.mmio.wr32(kRegClockCtl, (0x0Eu << 16));
    udelay(50u);

    /* Ensure BCM2712 SD pin timing is active before changing clock */
    uint32_t psel = g_ctl.mmio.rd32(kCfgSdPinSel);
    g_ctl.mmio.wr32(kCfgSdPinSel, (psel & ~3u) | 2u);
}

bool enable_clock(uint32_t target_hz, uint32_t clk) noexcept {
    g_ctl.mmio.wr32(kRegClockCtl, (0x0Eu << 16) | clk);

    bool stable = false;
    const Deadline dl(100000ULL);
    for (;;) {
        if ((g_ctl.mmio.rd32(kRegClockCtl) & 0x02u) != 0u) {
            stable = true;
            break;
        }
        if (dl.expired()) break;
        udelay(2u);
    }
    if (!stable) {
        klog("[pectin:sd] internal clock failed to stabilize (target=%u Hz)\n", target_hz);
        return false;
    }

    g_ctl.mmio.wr32(kRegClockCtl, (0x0Eu << 16) | clk | 0x04u);
    udelay(2000u);
    return true;
}


bool wait_inhibit(uint32_t mask, uint32_t timeout_ms) noexcept {
    const Deadline dl(static_cast<uint64_t>(timeout_ms) * 1000ULL);
    for (uint32_t i = 0;; ++i) {
        if ((g_ctl.mmio.rd32(command::present) & mask) == 0u) return true;
        if (dl.expired()) return false;
        if (i < 64u) __asm__ volatile("yield");
        else udelay(5u);
    }
}

constexpr unsigned kSdhciIntId = 305u;        /* BCM2712 mmc0 GIC SPI 273 */
constexpr uint32_t kIntCdBits = (1u << 6) | (1u << 7); /* Card Insertion | Card Removal */

int64_t sdhci_relay(bool enable) noexcept {
    register uint64_t x0 __asm__("x0") = 0x77770008ULL;
    register uint64_t x1 __asm__("x1") = kSdhciIntId;
    register uint64_t x2 __asm__("x2") = enable ? 1u : 0u;
    __asm__ volatile("hvc #0" : "+r"(x0) : "r"(x1), "r"(x2) : "memory");
    return static_cast<int64_t>(x0);
}

void sdhci_irq_handler(OSObject *, void *, IOService *, int) noexcept {
    if (!g_ctl.irq_lock) return;
    kpi_IOSimpleLockLock(g_ctl.irq_lock);
    const uint32_t st = g_ctl.mmio.rd32(command::interrupt);
    if ((st & kIntCdBits) != 0u) {
        g_ctl.mmio.wr32(command::interrupt, st & kIntCdBits);
        g_ctl.cd_pending = true;
        (void)kpi_thread_wakeup_prim(&g_ctl.cd_chan, false, 0);
    }
    if (g_ctl.wait_mask && (st & (g_ctl.wait_mask | 0x8000u)) != 0u) {
        g_ctl.wait_mask = 0u;
        g_ctl.mmio.wr32(kRegIntSigEn, g_ctl.cd_enabled ? kIntCdBits : 0u);
        (void)kpi_thread_wakeup_prim(&g_ctl.wait_chan, false, 0);
    } else if (!g_ctl.wait_mask && (st & ~kIntCdBits) != 0u) {
        g_ctl.mmio.wr32(kRegIntSigEn, g_ctl.cd_enabled ? kIntCdBits : 0u);
    }
    kpi_IOSimpleLockUnlock(g_ctl.irq_lock);
}

void setup_sdhci_irq() noexcept {
    if (g_ctl.irq_enabled || !g_ctl.hw_ready) return;
    g_ctl.irq_lock = kpi_IOSimpleLockAlloc();
    if (!g_ctl.irq_lock) return;
    IORegistryEntry *entry = kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/mmc0");
    if (!entry) return;
    g_ctl.irq_nub = static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry, "IOService"));
    if (!g_ctl.irq_nub) {
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return;
    }
    auto *owner = reinterpret_cast<OSObject *>(g_ctl.irq_nub);
    if (kpi_IOService_registerInterrupt(g_ctl.irq_nub, 0, owner, sdhci_irq_handler, nullptr) != kIOReturnSuccess) return;
    if (kpi_IOService_enableInterrupt(g_ctl.irq_nub, 0) != kIOReturnSuccess || sdhci_relay(true) != 0) {
        (void)kpi_IOService_unregisterInterrupt(g_ctl.irq_nub, 0);
        return;
    }
    g_ctl.mmio.wr32(kRegIntStsEn, 0xFFFFFFFFu);
    g_ctl.mmio.wr32(command::interrupt, kIntCdBits);
    g_ctl.mmio.wr32(kRegIntSigEn, g_ctl.cd_enabled ? kIntCdBits : 0u);
    g_ctl.irq_enabled = true;
    klog("[pectin:sd] SDHCI interrupt enabled (GIC INTID=%u)\n", kSdhciIntId);
}

/* Wait for NORMAL/ERROR_INT_STATUS matching `mask` (or error summary bit 15):
 * interrupt-driven when /arm-io/mmc0 IRQ is active, polled during early boot. */
uint32_t poll_int(uint32_t mask, uint64_t timeout_us, uint32_t spin = 256u) noexcept {
    const uint64_t end_us = now_usec() + timeout_us;
    for (uint32_t i = 0;; ++i) {
        const uint32_t st = g_ctl.mmio.rd32(command::interrupt);
        if ((st & (mask | 0x8000u)) != 0u) return st;
        const uint64_t now = now_usec();
        if (now >= end_us) return 0u;
        if (i < 32u) {
            __asm__ volatile("yield");
            continue;
        }
        if (g_ctl.irq_enabled && g_ctl.irq_lock) {
            uint64_t delta = 0;
            kpi_nanoseconds_to_absolutetime((end_us - now) * 1000ULL, &delta);
            const uint64_t abs_dl = kpi_mach_absolute_time() + delta;

            const bool irq = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(g_ctl.irq_lock);
            const uint32_t st2 = g_ctl.mmio.rd32(command::interrupt);
            int ws = 0;
            if ((st2 & (mask | 0x8000u)) == 0u) {
                g_ctl.wait_mask = mask;
                g_ctl.mmio.wr32(kRegIntSigEn, mask | 0xFFFF8000u | (g_ctl.cd_enabled ? kIntCdBits : 0u));
                ws = kpi_assert_wait_deadline(&g_ctl.wait_chan, kThreadUnint, abs_dl);
            }
            kpi_IOSimpleLockUnlock(g_ctl.irq_lock);
            kpi_ml_set_interrupts_enabled(irq);
            if ((st2 & (mask | 0x8000u)) != 0u) return st2;
            if (ws == kThreadWaiting) (void)kpi_thread_block(nullptr);
            continue;
        }
        if (i < spin) __asm__ volatile("yield");
        else udelay(1u);
    }
}

struct CardPort {
    bool available(unsigned mask) const noexcept { return wait_inhibit(mask, 500); }
    uint32_t poll(command::Event event, uint64_t budget, unsigned spins) const noexcept {
        return poll_int(event, budget, spins);
    }
    void recover() const noexcept { reset_lines(6); }
    void inhibited(unsigned index) const noexcept {
        klog("[pectin:sd] CMD%u inhibit timeout (PSTATE=0x%08x)\n", index, g_ctl.mmio.rd32(command::present));
    }
    void busy_expired(unsigned index) const noexcept {
        klog("[pectin:sd] CMD%u busy did not end within %llu ms\n", index,
             static_cast<unsigned long long>(command::busy_timeout / 1000));
    }
    void receive(uint8_t *bytes, unsigned count) const noexcept {
        const auto *port = reinterpret_cast<volatile uint32_t *>(g_ctl.mmio.raw() + command::data);
        for (unsigned i = 0; i < count; i += 4) {
            const uint32_t value = *port;
            for (unsigned k = 0; k < 4 && i + k < count; ++k)
                bytes[i + k] = uint8_t(value >> (8 * k));
        }
        __asm__ volatile("dsb sy" ::: "memory");
    }
};


/* SD 3.01 CMD11 3.3V -> 1.8V signaling switch (uses gio_aon pin 3 = 1) */
bool switch_to_1v8_signaling() noexcept {

    /* 1. Stop SDCLK and wait for DAT[3:0] (PSTATE bits [23:20]) to go LOW */
    uint32_t clk = g_ctl.mmio.rd32(kRegClockCtl);
    g_ctl.mmio.wr32(kRegClockCtl, clk & ~0x04u);

    bool dat_low = false;
    for (const Deadline dl(10000ULL);;) {
        if (((g_ctl.mmio.rd32(command::present) >> 20) & 0x0Fu) == 0u) {
            dat_low = true;
            break;
        }
        if (dl.expired()) break;
        udelay(2u);
    }
    if (!dat_low) {
        klog("[pectin:sd] CMD11 DAT[3:0] stayed high (PSTATE=0x%08x)\n",
             g_ctl.mmio.rd32(command::present));
        return false;
    }

    /* 2. Switch hardware 1.8V I/O regulator + SDHCI 1.8V Signaling Enable */
    gio_set_sd_rails(true, true);
    uint16_t hc2 = g_ctl.mmio.rd16(kRegHostCtl2_16);
    hc2 |= kHc2Sig1v8;
    g_ctl.mmio.wr16(kRegHostCtl2_16, hc2);
    udelay(6000u);  /* regulator-settling-time-us = 5000 + margin */

    if ((g_ctl.mmio.rd16(kRegHostCtl2_16) & kHc2Sig1v8) == 0u) {
        klog("[pectin:sd] HOST_CTL2 1.8V bit did not stick\n");
        return false;
    }

    /* 3. Re-enable SDCLK and wait >= 1 ms for DAT[3:0] to return HIGH */
    g_ctl.mmio.wr32(kRegClockCtl, clk | 0x04u);
    udelay(2000u);

    bool dat_high = false;
    for (const Deadline dl(10000ULL);;) {
        if (((g_ctl.mmio.rd32(command::present) >> 20) & 0x0Fu) == 0x0Fu) {
            dat_high = true;
            break;
        }
        if (dl.expired()) break;
        udelay(2u);
    }
    if (!dat_high) {
        klog("[pectin:sd] CMD11 DAT[3:0] did not return high at 1.8V (PSTATE=0x%08x)\n",
             g_ctl.mmio.rd32(command::present));
        return false;
    }
    return true;
}

/* SDHCI v3.0 Hardware CMD19 64-byte Sampling Clock Tuning (for SDR104 / SDR50) */
struct TuningPort : CardPort {
    uint32_t rd32(unsigned offset) const { return g_ctl.mmio.rd32(offset); }
    void wr32(unsigned offset, uint32_t value) const { g_ctl.mmio.wr32(offset, value); }
    uint16_t read_control2() const { return g_ctl.mmio.rd16(kRegHostCtl2_16); }
    void write_control2(uint16_t value) const { g_ctl.mmio.wr16(kRegHostCtl2_16, value); }
    uint64_t deadline(uint64_t us) const { return Deadline(us).end; }
    bool expired(uint64_t end) const { return Deadline::reached(end); }
};

/* =========================================================================
 * Data Transfer Engines: 64-bit ADMA2 Scatter-Gather Direct DMA + PIO Fallback
 * ========================================================================= */

EngineRequest engine_request(const RetryRequest *request) noexcept {
    return {request->lba, g_ctl.desc_pa, request->count, g_ctl.capacity.blocks(), request->read,
            g_ctl.sdhc, g_ctl.has_cmd23, g_ctl.use_adma2 && g_ctl.desc_va};
}

static_assert(kRegSdmaArg2 == 0 && kRegHostCtl1 == 0x28 && kRegAutoCmdErr == 0x3c && kRegAdmaErr == 0x54);
static_assert(kRegAdmaAddrLo == 0x58 && kRegAdmaAddrHi == 0x5c && kDataTimeoutUs == 3000000 && kBlockSize == 512);

constexpr EngineOps kEngineOps{
    wait_inhibit,
    [](uint32_t reg) noexcept { return g_ctl.mmio.rd32(reg); },
    [](uint32_t reg, uint32_t value) noexcept { g_ctl.mmio.wr32(reg, value); },
    poll_int,
    [](uint64_t us) noexcept { return Deadline(us).end; },
    Deadline::reached,
    [](bool spin) noexcept {
        if (spin) __asm__ volatile("yield");
        else udelay(1u);
    },
    [](const RetryRequest *request, uint32_t block) noexcept {
        auto *data_port = reinterpret_cast<volatile uint32_t *>(g_ctl.mmio.raw() + command::data);
        auto *words = reinterpret_cast<uint32_t *>(request->buffer + static_cast<size_t>(block) * 512u);
        if (request->read) {
            for (uint32_t w = 0; w < 128u; ++w) words[w] = *data_port;
        } else {
            for (uint32_t w = 0; w < 128u; ++w) *data_port = words[w];
        }
        __asm__ volatile("dsb sy" ::: "memory");
    },
    [](const RetryRequest *request) noexcept -> Scatter {
        if (request->segments)
            return {g_ctl.desc_va, request->segments, kMaxAdmaDescs, request->segment_count};
        return {g_ctl.desc_va, g_ctl.dma_segs, kMaxAdmaDescs, g_ctl.dma_seg_count};
    },
    [](uint32_t count) noexcept { cpu_cache_clean_inv(g_ctl.desc_va, static_cast<size_t>(count) * sizeof(Descriptor)); },
    [](const RetryRequest *request, uint32_t bytes) noexcept {
        void *cache = request->segments ? request->cache : g_ctl.bounce;
        if (cache) cpu_cache_clean_inv(cache, bytes);
    },
    [](const RetryRequest *request, uint32_t st, uint32_t aerr, uint32_t cerr) noexcept {
        klog("[pectin:sd] ADMA2 err st=0x%08x admaErr=0x%x acmdErr=0x%x lba=%llu cnt=%u\n",
             st, aerr, cerr, static_cast<unsigned long long>(request->lba), request->count);
    },
    [](const RetryRequest *request, uint32_t st) noexcept {
        klog("[pectin:sd] ADMA2 transfer timeout lba=%llu cnt=%u rd=%d st=0x%08x\n",
             static_cast<unsigned long long>(request->lba), request->count, request->read ? 1 : 0, st);
    },
};

constexpr RetryOps kRetryOps{
    [](const RetryRequest *request) noexcept -> RetrySettings {
        return {g_ctl.active_mhz, g_ctl.use_adma2 && request->buffer == g_ctl.bounce, g_ctl.uhs_1v8, g_ctl.recovering};
    },
    &kEngineOps,
    engine_request,
    []() noexcept { return g_ctl.cd_enabled && card_physically_absent_fast(); },
    [](const RetryRequest *request) noexcept {
        klog("[pectin:sd] transfer aborted: card removed (lba=%llu cnt=%u rd=%d)\n",
             static_cast<unsigned long long>(request->lba), request->count, request->read ? 1 : 0);
    },
    [](uint32_t loops) noexcept { klog("[pectin:sd] retuning failed (loops=%u)\n", loops); },
    [](uint32_t us) noexcept { udelay(us); },
    [](const RetryRequest *request, bool adma) noexcept {
        klog("[pectin:sd] transfer failed after 3 attempts (lba=%llu cnt=%u rd=%d adma=%d)\n",
             static_cast<unsigned long long>(request->lba), request->count, request->read ? 1 : 0, adma ? 1 : 0);
    },
    []() noexcept { return g_ctl.health; },
    [](bus::Health health) noexcept { g_ctl.health = health; },
    []() noexcept -> CardKey {
        return {{g_ctl.cid[0], g_ctl.cid[1], g_ctl.cid[2], g_ctl.cid[3]}, g_ctl.block_count};
    },
    [](unsigned next) noexcept {
        const bool read_only = g_ctl.read_only;
        klog("[pectin:sd] %llu of %llu commands failed at %u MHz -> stepping down to %u MHz\n",
             static_cast<unsigned long long>(g_ctl.health.failures),
             static_cast<unsigned long long>(g_ctl.health.commands), g_ctl.active_mhz, next);
        g_ctl.recovering = true;
        g_ctl.speed_limit = next;
        return read_only;
    },
    [](bool read_only) noexcept {
        g_ctl.recovering = false;
        g_ctl.read_only = read_only;
    },
    [](unsigned next) noexcept {
        __atomic_store_n(&g_ctl.online, false, __ATOMIC_RELEASE);
        klog("[pectin:sd] card did not come back at %u MHz -> offline\n", next);
    },
    [](const RetryRequest *request, uint32_t count) noexcept {
        return request->buffer != g_ctl.bounce || count <= g_ctl.capacity.blocks();
    },
    led::sd_request,
};

/* =========================================================================
 * Card Initialization: UHS-I SDR104 (200 MHz) + Tuning + Safe Fallback
 * ========================================================================= */

void power_off_slot_locked() noexcept {
    if (!g_ctl.mmio.valid()) return;
    gate_clock();
    g_ctl.mmio.wr32(kRegHostCtl1, 0u);
    g_ctl.mmio.wr16(kRegHostCtl2_16, 0u);
    gio_set_sd_rails(false, false);
}

uint64_t g_pass_start_us = 0;

/* Every step of an init pass is bounded on its own; this caps the whole pass. */
bool pass_budget_ok(const char *stage) noexcept {
    const uint64_t dt = now_usec() - g_pass_start_us;
    if (dt <= kInitPassBudgetUs) return true;
    klog("[pectin:sd] init pass over budget at %s (%llu ms > %llu ms) -> giving up\n", stage,
         static_cast<unsigned long long>(dt / 1000ULL),
         static_cast<unsigned long long>(kInitPassBudgetUs / 1000ULL));
    return false;
}


/* Apply the DT pin configuration of the CD line (sd_card_g + pull-up) the way Linux pinctrl
 * does for sdio1's "default" state. The AON field layout differs between BCM2712 steppings and
 * the kext gets no firmware DT, so the stepping comes from the board revision: every Pi 5
 * revision 1.1 board (incl. the D0-only 1 GB and 16 GB models) is D0, revision 1.0 is C1. The
 * tree's file name does not tell: D0 boards load bcm2712-rpi-5-b.dtb too, plus an overlay.
 * boot-arg pectin_bcm2712_d0=0|1 overrides. Unknown boards are left untouched. Returns true
 * when the pull-up was applied. */
bool configure_cd_pin() noexcept {
    if (!g_ctl.pinctrl_aon.valid()) return false;
    pectin::mbox::Telemetry tel{};
    pectin::mbox::query_telemetry(tel);
    const uint32_t rev = tel.board_rev;
    const bool new_style = (rev & (1u << 23)) != 0u;
    const uint32_t type = (rev >> 4) & 0xFFu;
    int d0 = -1;
    if (new_style && (type == 0x17u || type == 0x18u || type == 0x19u || type == 0x1Au)) {
        d0 = (type == 0x17u) ? (((rev & 0xFu) >= 1u) ? 1 : 0) : 1;  /* Pi 5 rev 1.1+ / CM5 / Pi 500 / CM5 Lite = D0 */
    }
    int forced = -1;
    if (kpi_PE_parse_boot_argn("pectin_bcm2712_d0", &forced, sizeof(forced)) && (forced == 0 || forced == 1)) {
        d0 = forced;
    }
    if (d0 < 0) {
        klog("[pectin:sd] CD pinconf: board rev 0x%06x is not a Pi 5 -> AON pinctrl left as is\n", rev);
        return false;
    }
    const AonCdLayout &l = d0 ? kAonCdD0 : kAonCdC0;
    const uint32_t mux0 = g_ctl.pinctrl_aon.rd32(kAon5MuxWord * 4u);
    const uint32_t pad0 = g_ctl.pinctrl_aon.rd32(l.pull_word * 4u);
    uint32_t mux = (mux0 & ~(0xFu << kAon5MuxShift)) | (l.fsel_sd_card_g << kAon5MuxShift);
    uint32_t pad = (pad0 & ~(0x3u << l.pull_shift)) | (kPullUp << l.pull_shift);
    g_ctl.pinctrl_aon.wr32(l.pull_word * 4u, pad);
    g_ctl.pinctrl_aon.wr32(kAon5MuxWord * 4u, mux);
    mux = g_ctl.pinctrl_aon.rd32(kAon5MuxWord * 4u);
    pad = g_ctl.pinctrl_aon.rd32(l.pull_word * 4u);
    klog("[pectin:sd] CD pinconf: board rev 0x%06x -> BCM2712 %s%s layout; aon_gpio5 fsel %u->%u "
         "(sd_card_g) pull %u->%u (2=up)\n",
         rev, l.name, forced >= 0 ? " (boot-arg)" : "",
         (mux0 >> kAon5MuxShift) & 0xFu, (mux >> kAon5MuxShift) & 0xFu,
         (pad0 >> l.pull_shift) & 0x3u, (pad >> l.pull_shift) & 0x3u);
    /* Charge the line through the ~50 kOhm pad pull-up before sampling (tens of us; 2 ms margin). */
    udelay(2000u);
    return ((pad >> l.pull_shift) & 0x3u) == kPullUp;
}

/* Card detect before touching the slot's power rails.
 *  - Primary: SD_CDET_N on gio_aon pin 5 (bcm2712-rpi-5-b.dts: cd-gpios = <&gio_aon 5 ACTIVE_LOW>),
 *    sampled 5x over 10 ms and only trusted when all samples agree and the pin is an input.
 *  - Secondary: SDHCI PRESENT_STATE CARD_INSERTED/CARD_STATE_STABLE. On the Pi 5 the controller's
 *    own CD input reads "inserted" with an empty slot (PSTATE=0x1fff0000 on every no-card boot),
 *    so it can only ever prove absence (stable && !inserted), never presence.
 *  boot-arg pectin_sdhci_cd=0 ignores card detect (always probe). */
CardDetect detect_card() noexcept {
    int use_cd = 1;
    kpi_PE_parse_boot_argn("pectin_sdhci_cd", &use_cd, sizeof(use_cd));
    g_ctl.cd_enabled = (use_cd != 0);

    const bool pulled_up = configure_cd_pin();
    g_ctl.cd_pulled_up = pulled_up;
    uint32_t iodir = 0xFFFFFFFFu, lvl_or = 0u, lvl_and = kPinCdetN;
    if (g_ctl.gio_aon.valid()) {
        iodir = g_ctl.gio_aon.rd32(kGioIoDir);
        for (uint32_t i = 0; i < 5u; ++i) {
            const uint32_t d = g_ctl.gio_aon.rd32(kGioData) & kPinCdetN;
            lvl_or |= d;
            lvl_and &= d;
            if (i + 1u < 5u) udelay(2500u);
        }
    }
    const uint32_t ps = g_ctl.mmio.rd32(command::present);
    const auto detection = pectin_sdhci_detect((iodir & kPinCdetN) != 0, lvl_or != 0, lvl_and != 0,
                                               pulled_up, ps, g_ctl.cd_enabled);
    const auto gpio_cd = detection.gpio;
    const auto result = detection.observed;

    klog("[pectin:sd] card detect: SD_CDET_N=%s (iodir5=%u pullup=%u) PSTATE=0x%08x (ins=%u stable=%u cdpin=%u) -> %s%s\n",
         gpio_cd == CardDetect::Unknown ? "?" : (lvl_or ? "1" : "0"),
         (iodir >> 5) & 1u, pulled_up ? 1u : 0u, ps, (ps & kPsCardInserted) ? 1u : 0u, (ps & kPsCardStable) ? 1u : 0u,
         (ps & kPsCdPinLevel) ? 1u : 0u,
         result == CardDetect::Present ? "card present" : (result == CardDetect::Absent ? "no card" : "unknown (probing)"),
         use_cd ? "" : " [ignored: pectin_sdhci_cd=0]");
    return detection.effective;
}

struct CardBus : TuningPort {
    uint64_t blocks() const { return g_ctl.block_count; }
    uint8_t *bounce() const { return g_ctl.bounce; }
    const uint8_t *snapshot(uint32_t bytes) const {
        // Keep the existing scratch offset, including during nested recovery.
        uint8_t *saved = g_ctl.bounce + 4096u;
        mem_copy(saved, g_ctl.bounce, bytes);
        return saved;
    }
    bool matches(const uint8_t *saved, uint32_t bytes) const {
        for (uint32_t i = 0; i < bytes; ++i) {
            if (g_ctl.bounce[i] != saved[i]) return false;
        }
        return true;
    }

    void log_capabilities(bus::Capabilities caps) const {
        klog("[pectin:sd] CMD6 caps: access_g1=0x%02x curlim_g4=0x%02x\n", caps.access, caps.current);
    }
    bool time_left(const char *name) const { return pass_budget_ok(name); }

    uint32_t read_control1() const { return g_ctl.mmio.rd32(kRegHostCtl1); }
    void write_control1(uint32_t value) const { g_ctl.mmio.wr32(kRegHostCtl1, value); }
    uint32_t prepare_clock() const {
        gate_clock();
        return g_ctl.base_clock_hz;
    }
    bool start_clock(uint32_t hz, uint32_t control) const { return enable_clock(hz, control); }

    void log_tuning(bus::Mode mode, unsigned current, bus::Tuning result, bool ready) const {
        const uint32_t loops = result.loops;
        const bool tuned = result.tuned;
        if (ready && mode == bus::sdr104)
            klog("[pectin:sd] SDR104 200MHz TUNED & VERIFIED! (loops=%u HC2=0x%04x curLim=%u)\n",
                 loops, g_ctl.mmio.rd16(kRegHostCtl2_16), current);
        else if (ready)
            klog("[pectin:sd] SDR50 100MHz TUNED & VERIFIED! (loops=%u HC2=0x%04x)\n",
                 loops, g_ctl.mmio.rd16(kRegHostCtl2_16));
        else if (mode == bus::sdr104)
            klog("[pectin:sd] SDR104 tuning/verify failed (tuned=%d loops=%u) -> trying SDR50\n",
                 tuned ? 1 : 0, loops);
    }
};

static_assert(kRespNone == 0 && kResp136 == 9 && kResp48 == 0x1a && kResp48NoCrc == 2 && kResp48Busy == 0x1b);
static_assert(kAcmd41TimeoutUs == 1000000);

bool begin_card_pass(bool allow_uhs_1v8) noexcept;
void publish_card(void *, Identification card, bus::Selection selected) noexcept;

constexpr StartOps kStartOps{
    []() noexcept { return now_usec(); },
    [](uint32_t us) noexcept { udelay(us); },
    [](uint32_t index) noexcept {
        if (index == 11)
            klog("[pectin:sd] CMD11 1.8V switch failed -> retrying clean 3.3V init\n");
        else
            klog("[pectin:sd] CMD%u failed\n", index);
    },
    [](const PowerReport *r) noexcept {
        if (!r->ready) {
            klog("[pectin:sd] ACMD41 timeout after %llu ms (%u tries, CMD55 fail=%u ACMD41 fail=%u, v2=%d ocr=0x%08x) "
                 "-> card not usable\n",
                 static_cast<unsigned long long>(r->ms), r->attempts, r->cmd55_failures,
                 r->acmd41_failures, r->v2 ? 1 : 0, r->ocr);
        } else {
            klog("[pectin:sd] ACMD41 ready after %llu ms (%u tries, v2=%d ocr=0x%08x)\n",
                 static_cast<unsigned long long>(r->ms), r->attempts, r->v2 ? 1 : 0, r->ocr);
        }
    },
    [](bool high_capacity) noexcept { g_ctl.sdhc = high_capacity; },
    switch_to_1v8_signaling,
    [](uint32_t ocr) noexcept {
        g_ctl.uhs_1v8 = true;
        klog("[pectin:sd] CMD11 1.8V UHS-I signaling switch OK! (ocr=0x%08x)\n", ocr);
    },
    [](const uint32_t *words) noexcept {
        for (unsigned i = 0; i < 4; ++i) g_ctl.cid[i] = words[i];
    },
    [](uint32_t address) noexcept { g_ctl.rca = address; },
    [](uint64_t bytes, uint64_t blocks) noexcept {
        g_ctl.capacity_bytes = bytes;
        g_ctl.block_count = blocks;
    },
    []() noexcept { g_ctl.mmio.wr32(kRegHostCtl1, 0x00000F02u); },
    [](const uint8_t *scr, bool counted) noexcept {
        for (unsigned i = 0; i < 8; ++i) g_ctl.scr[i] = scr[i];
        g_ctl.has_scr = true;
        g_ctl.has_cmd23 = counted;
        klog("[pectin:sd] SCR=%02x%02x%02x%02x cmd23=%d\n",
             scr[0], scr[1], scr[2], scr[3], counted ? 1 : 0);
    },
    [](uint8_t speed) noexcept { g_ctl.speed_class = speed; },
    []() noexcept {
        int no_uhs = 0;
        kpi_PE_parse_boot_argn("pectin_sdhci_no_uhs", &no_uhs, sizeof(no_uhs));
        return no_uhs != 0;
    },
    begin_card_pass,
    [](void *) noexcept {
        int max_mhz = 200;
        kpi_PE_parse_boot_argn("pectin_sdhci_mhz", &max_mhz, sizeof(max_mhz));
        return ModeRequest{max_mhz, g_ctl.speed_limit, g_ctl.uhs_1v8};
    },
    publish_card,
    [](bool no_response) noexcept {
        if (no_response)
            klog("[pectin:sd] no response to CMD8/CMD55 at 3.3V -> no card in the slot, skipping 3.3V retry\n");
        else
            klog("[pectin:sd] UHS-I init pass failed -> falling back to 3.3V High-Speed\n");
    },
    power_off_slot_locked,
    [](bool ok, uint64_t ms) noexcept {
        klog("[pectin:sd] card init %s in %llu ms\n", ok ? "OK" : "FAILED", static_cast<unsigned long long>(ms));
    },
};

// All invocation-specific state lives on the Rust stack. The slot lock
// serializes this stateless port and its controller, including verification.
CardBus g_card_port;
constexpr auto kCommands = command::callbacks(g_card_port);
constexpr auto kTuner = bus::make_tuner(g_card_port, kCommands);
constexpr auto kCard = bus::make_card(g_card_port, kTuner, kRetryOps, kStartOps);

bool begin_card_pass(bool allow_uhs_1v8) noexcept {
    g_pass_start_us = now_usec();
    const uint32_t cap0 = g_ctl.mmio.rd32(kRegCap0);
    const uint32_t cap1 = g_ctl.mmio.rd32(kRegCap1);
    const uint32_t pstate0 = g_ctl.mmio.rd32(command::present);
    if (allow_uhs_1v8) {
        klog("[pectin:sd] CAP0=0x%08x CAP1=0x%08x PSTATE=0x%08x\n", cap0, cap1, pstate0);
    }

    uint32_t base_mhz = (cap0 >> 8) & 0xFFu;
    if (base_mhz == 0u) base_mhz = 200u;
    g_ctl.base_clock_hz = base_mhz * 1000000u;
    g_ctl.uhs_1v8 = false;
    g_ctl.has_cmd23 = false;
    g_ctl.has_scr = false;
    g_ctl.speed_class = 0u;
    for (uint32_t i = 0; i < 8u; ++i) g_ctl.scr[i] = 0u;
    g_ctl.mode_name = "HS-50";

    /* Configure BCM2712 Delay-Line PHY before card init */
    cfg_init_2712(base_mhz);

    /* Clean hardware power-cycle of microSD VCC & 1.8V rail via gio_aon */
    g_ctl.mmio.wr32(kRegHostCtl1, 0u);
    g_ctl.mmio.wr16(kRegHostCtl2_16, 0u);
    gio_set_sd_rails(false, false);
    udelay(25000u);
    gio_set_sd_rails(true, false);
    udelay(25000u);

    if (!reset_lines(0x01u)) {
        klog("[pectin:sd] SW_RESET_ALL failed\n");
        return false;
    }

    g_ctl.mmio.wr16(kRegHostCtl2_16, 0u);
    g_ctl.mmio.wr32(kRegHostCtl1, 0x00000F00u);  /* 3.3V | Bus Power ON */
    udelay(15000u);

    g_ctl.mmio.wr32(kRegIntStsEn, 0xFFFFFFFFu);
    g_ctl.mmio.wr32(kRegIntSigEn, (g_ctl.irq_enabled && g_ctl.cd_enabled) ? kIntCdBits : 0u);
    g_ctl.mmio.wr32(command::interrupt, 0xFFFFFFFFu);

    return true;
}

void publish_card(void *, Identification card, bus::Selection selected) noexcept {
    const uint32_t cid3 = card.cid3, cid2 = card.cid2, csd_ver = card.version;
    if (selected.name) g_ctl.mode_name = selected.name;
    if (!selected.mhz) return;
    g_ctl.active_mhz = selected.mhz;

    g_ctl.read_only = false;
    int rw_arg = 1;
    if (kpi_PE_parse_boot_argn("pectin_sdhci_rw", &rw_arg, sizeof(rw_arg)) && rw_arg == 0) {
        g_ctl.read_only = true;
    }

    klog("[pectin:sd] ONLINE! mode=%s clk=%uMHz dma=%s cmd23=%d RCA=0x%04x "
         "SDHC=%d CSDv%u CID=%08x:%08x ro=%d sectors=%llu (%llu MiB)\n",
         g_ctl.mode_name, g_ctl.active_mhz, g_ctl.use_adma2 ? "ADMA2-64" : "PIO",
         g_ctl.has_cmd23 ? 1 : 0,
         g_ctl.rca >> 16, g_ctl.sdhc ? 1 : 0, csd_ver + 1u, cid3, cid2,
         g_ctl.read_only ? 1 : 0,
         static_cast<unsigned long long>(g_ctl.block_count),
         static_cast<unsigned long long>(g_ctl.capacity_bytes / (1024ULL * 1024ULL)));
}

void reset_card_health_locked() noexcept {
    /* New media starts at full speed with a clean record, as AppleSDXC's ResetState does. */
    if (!g_ctl.recovering) {
        g_ctl.speed_limit = 0;
        g_ctl.health = {};
    }
}


/* =========================================================================
 * IOBlockStorageDevice virtual method implementations
 * ========================================================================= */
const OSMetaClass *mc_getMetaClass(const void *) noexcept { return g_meta.as_meta(); }
OSObject *mc_alloc(const OSMetaClass *) noexcept { return nullptr; }
void dtor_noop(void *) noexcept {}

IOReturn blk_doEjectMedia(void *self) noexcept {
    if (g_ctl.is_root_card) return kIOReturnUnsupported;
    if (!g_ctl.lock) return kIOReturnOffline;
    kpi_IOLockLock(g_ctl.lock);
    const bool active = is_active_instance(self);
    if (active) {
        __atomic_store_n(&g_ctl.ejected, true, __ATOMIC_RELEASE);
        __atomic_store_n(&g_ctl.online, false, __ATOMIC_RELEASE);
        power_off_slot_locked();
    }
    kpi_IOLockUnlock(g_ctl.lock);
    if (active) {
        update_slot_card_properties(false);
        klog("[pectin:sd] Ejected SD card -> slot powered off (safe to remove)\n");
    }
    return kIOReturnSuccess;
}
IOReturn blk_doFormatMedia(void *, uint64_t) noexcept { return kIOReturnUnsupported; }

uint32_t blk_doGetFormatCapacities(const void *self, uint64_t *capacities, uint32_t max_count) noexcept {
    if (!is_active_instance(self)) return 0u;
    if (capacities && max_count >= 1u) capacities[0] = g_ctl.capacity_bytes;
    return 1u;
}

IOReturn blk_doLockUnlockMedia(void *, bool) noexcept { return kIOReturnUnsupported; }
IOReturn blk_doSynchronizeCache(void *self) noexcept {
    if (!is_active_instance(self) || !__atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE)) {
        return kIOReturnNotReady;
    }
    return kIOReturnSuccess;
}
IOReturn blk_doSynchronize(void *self, uint64_t, uint64_t, uint32_t) noexcept {
    return blk_doSynchronizeCache(self);
}

char *blk_getVendorString(void *) noexcept {
    static char s[] = "";
    return s;
}
char *blk_getProductString(void *self) noexcept {
    return instance_identity(self).name;
}
char *blk_getRevisionString(void *self) noexcept {
    return instance_identity(self).revision;
}
char *blk_getAdditionalInfo(void *self) noexcept {
    return instance_identity(self).transport;
}

IOReturn blk_reportBlockSize(void *, uint64_t *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = kBlockSize;
    return kIOReturnSuccess;
}

IOReturn blk_reportMaxValidBlock(void *self, uint64_t *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    if (!is_active_instance(self) || g_ctl.block_count == 0u) {
        *out = 0ULL;
        return kIOReturnOffline;
    }
    *out = g_ctl.block_count - 1ULL;
    return kIOReturnSuccess;
}

IOReturn blk_reportMediaState(void *self, bool *media_present, bool *changed_state) noexcept {
    const bool present = is_active_instance(self) &&
                         __atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE) &&
                         !__atomic_load_n(&g_ctl.ejected, __ATOMIC_ACQUIRE);
    if (media_present) *media_present = present;
    if (changed_state) *changed_state = false;
    return kIOReturnSuccess;
}

IOReturn blk_reportEjectability(void *, bool *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = !g_ctl.is_root_card;
    return kIOReturnSuccess;
}

IOReturn blk_reportLockability(void *, bool *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = false;
    return kIOReturnSuccess;
}

IOReturn blk_reportPollRequirements(void *, bool *poll_req, bool *poll_exp) noexcept {
    if (poll_req) *poll_req = false;
    if (poll_exp) *poll_exp = false;
    return kIOReturnSuccess;
}

IOReturn blk_reportRemovability(void *, bool *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = !g_ctl.is_root_card;
    return kIOReturnSuccess;
}

IOReturn blk_reportWriteProtection(void *, bool *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = g_ctl.read_only;
    return kIOReturnSuccess;
}

IOReturn blk_getWriteCacheState(void *, bool *out) noexcept {
    if (!out) return kIOReturnBadArgument;
    *out = false;
    return kIOReturnSuccess;
}

IOReturn blk_setWriteCacheState(void *, bool) noexcept { return kIOReturnUnsupported; }

IOReturn blk_doAsyncReadWrite(void *self, IOMemoryDescriptor *buffer, uint64_t block, uint64_t count,
                              IOStorageAttributes *, IOStorageCompletion *completion) noexcept {
    if (!buffer || !completion || !completion->action || !g_ctl.lock || count == 0u) {
        return kIOReturnBadArgument;
    }

    const IOByteCount length = count * kBlockSize;
    const IODirection dir = kpi_IOMemoryDescriptor_getDirection(buffer) & 0x3u;
    if (kpi_IOMemoryDescriptor_getLength(buffer) < length ||
        (dir != kIODirectionIn && dir != kIODirectionOut)) {
        return kIOReturnBadArgument;
    }

    kpi_IOLockLock(g_ctl.lock);
    if (!is_active_instance(self) || !__atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE) ||
        __atomic_load_n(&g_ctl.ejected, __ATOMIC_ACQUIRE)) {
        kpi_IOLockUnlock(g_ctl.lock);
        return kIOReturnOffline;
    }
    if (block >= g_ctl.block_count || count > g_ctl.block_count - block) {
        kpi_IOLockUnlock(g_ctl.lock);
        return kIOReturnBadArgument;
    }
    static uint32_t s_io_logs = 0;
    if (s_io_logs < 6u) {
        s_io_logs++;
        klog("[pectin:sd] I/O #%u dir=%u lba=%llu cnt=%llu\n",
             s_io_logs, dir, static_cast<unsigned long long>(block),
             static_cast<unsigned long long>(count));
    }
    if (dir == kIODirectionOut && g_ctl.read_only) {
        kpi_IOLockUnlock(g_ctl.lock);
        complete_storage(completion, kIOReturnLockedWrite, 0u);
        return kIOReturnSuccess;
    }

    const bool write = dir == kIODirectionOut;
    IOMemoryMap *buf_map = g_ctl.use_adma2 ? kpi_IOMemoryDescriptor_map(buffer, 0u) : nullptr;
    const uintptr_t buf_va = buf_map ? kpi_IOMemoryMap_getVirtualAddress(buf_map) : 0u;
    auto copy = [&](uint64_t offset, uint64_t bytes) {
        const auto copied = write
            ? kpi_IOMemoryDescriptor_readBytes(buffer, offset, g_ctl.bounce, bytes)
            : kpi_IOMemoryDescriptor_writeBytes(buffer, offset, g_ctl.bounce, bytes);
        return copied == bytes;
    };
    static_assert(kMaxAdmaDescs == 128);
    struct Mapping {
        void *instance;
        IOMemoryDescriptor *buffer;
        decltype(copy) &copy_bytes;
    } mapping{self, buffer, copy};
    const Io io{
        &mapping, reinterpret_cast<void *>(buf_va),
        [](void *ctx) noexcept {
            const auto &m = *static_cast<Mapping *>(ctx);
            return is_active_instance(m.instance) && __atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE) &&
                   !__atomic_load_n(&g_ctl.ejected, __ATOMIC_ACQUIRE);
        },
        [](void *ctx, uint64_t offset, uint64_t *length) noexcept {
            return storage::segment(static_cast<Mapping *>(ctx)->buffer, offset, length);
        },
        [](void *ctx, uint64_t offset, uint64_t bytes) noexcept {
            return static_cast<Mapping *>(ctx)->copy_bytes(offset, bytes);
        },
    };
    const auto result = pectin_sdhci_issue(&kCard, block, count, g_ctl.capacity.blocks(), write, &io);
    if (buf_map) kpi_OSObject_release(reinterpret_cast<const OSObject *>(buf_map));
    kpi_IOLockUnlock(g_ctl.lock);
    complete_storage(completion, result.complete ? kIOReturnSuccess : kIOReturnIOError, result.bytes);
    return kIOReturnSuccess;
}

bool setup_dma_buffers() noexcept {
    int no_dma = 0;
    kpi_PE_parse_boot_argn("pectin_sdhci_no_dma", &no_dma, sizeof(no_dma));

    g_ctl.dma_md = kpi_IOBufferMemoryDescriptor_withOptions(
        kIODirectionInOut, kDmaBufBytes, kHostPageSize);
    g_ctl.desc_md = kpi_IOBufferMemoryDescriptor_withOptions(
        kIODirectionInOut, kHostPageSize, kHostPageSize);

    if (g_ctl.dma_md && g_ctl.desc_md) {
        auto *dmd = reinterpret_cast<IOMemoryDescriptor *>(g_ctl.dma_md);
        auto *tmd = reinterpret_cast<IOMemoryDescriptor *>(g_ctl.desc_md);
        if (kpi_IOGeneralMemoryDescriptor_prepare(dmd, kIODirectionInOut) == kIOReturnSuccess &&
            kpi_IOGeneralMemoryDescriptor_prepare(tmd, kIODirectionInOut) == kIOReturnSuccess) {
            g_ctl.bounce = static_cast<uint8_t *>(kpi_IOBufferMemoryDescriptor_getBytesNoCopy(g_ctl.dma_md));
            if (g_ctl.bounce) g_ctl.capacity = {card::dmaBytes};
            g_ctl.desc_va = static_cast<Descriptor *>(kpi_IOBufferMemoryDescriptor_getBytesNoCopy(g_ctl.desc_md));
            IOByteCount tlen = 0;
            g_ctl.desc_pa = kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(tmd, 0u, &tlen, 0u);

            IOByteCount off = 0;
            g_ctl.dma_seg_count = 0u;
            while (off < kDmaBufBytes && g_ctl.dma_seg_count < kMaxAdmaDescs) {
                IOByteCount slen = 0;
                const uint64_t spa = kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(dmd, off, &slen, 0u);
                if (!spa || !slen) break;
                if (off + slen > kDmaBufBytes) slen = kDmaBufBytes - off;
                g_ctl.dma_segs[g_ctl.dma_seg_count++] = {spa, static_cast<uint32_t>(slen)};
                off += slen;
            }
            if (!no_dma && g_ctl.bounce && g_ctl.desc_va && g_ctl.desc_pa &&
                tlen >= sizeof(Descriptor) * kMaxAdmaDescs && off == kDmaBufBytes) {
                g_ctl.use_adma2 = true;
                klog("[pectin:sd] ADMA2-64 DMA ready: 512KiB (%u phys segs), desc_pa=0x%llx\n",
                     g_ctl.dma_seg_count, static_cast<unsigned long long>(g_ctl.desc_pa));
                return true;
            }
        }
    }

    /* Fallback to plain PIO bounce buffer if DMA buffer allocation failed */
    if (!g_ctl.bounce) {
        g_ctl.bounce = static_cast<uint8_t *>(kpi_IOMallocData(card::programmedBytes));
        if (g_ctl.bounce) g_ctl.capacity = {card::programmedBytes};
    }
    g_ctl.use_adma2 = false;
    return (g_ctl.bounce != nullptr);
}

}  // namespace

static bool ensure_meta() noexcept {
    if (g_meta_ready) return true;
    void *mod = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    if (!g_meta.init("PectinPi5SDHCI", &kpi_gMetaClass_IOBlockStorageDevice, kInstanceSize, mc_alloc)) {
        if (mod) kpi_OSMetaClass_postModLoad(mod);
        klog("[pectin:sd] failed to initialize OSMetaClass\n");
        return false;
    }
    if (mod) kpi_OSMetaClass_postModLoad(mod);
    g_vptr = clone_vtable(kpi_vtable_IOBlockStorageDevice, kpi::kVtableSlotsIOBlockStorageDevice);
    if (!g_vptr) {
        klog("[pectin:sd] failed to allocate vtable\n");
        return false;
    }

    set_vslot(g_vptr, kpi::kSlotDtorD1, dtor_noop);
    set_vslot(g_vptr, kpi::kSlotDtorD0, dtor_noop);
    set_vslot(g_vptr, kpi::kSlotGetMetaClass, mc_getMetaClass);
    set_vslot(g_vptr, kpi::kSlotBlkDoEjectMedia, blk_doEjectMedia);
    set_vslot(g_vptr, kpi::kSlotBlkDoFormatMedia, blk_doFormatMedia);
    set_vslot(g_vptr, kpi::kSlotBlkDoGetFormatCapacities, blk_doGetFormatCapacities);
    set_vslot(g_vptr, kpi::kSlotBlkDoLockUnlockMedia, blk_doLockUnlockMedia);
    set_vslot(g_vptr, kpi::kSlotBlkDoSynchronizeCache, blk_doSynchronizeCache);
    set_vslot(g_vptr, kpi::kSlotBlkGetVendorString, blk_getVendorString);
    set_vslot(g_vptr, kpi::kSlotBlkGetProductString, blk_getProductString);
    set_vslot(g_vptr, kpi::kSlotBlkGetRevisionString, blk_getRevisionString);
    set_vslot(g_vptr, kpi::kSlotBlkGetAdditionalInfo, blk_getAdditionalInfo);
    set_vslot(g_vptr, kpi::kSlotBlkReportBlockSize, blk_reportBlockSize);
    set_vslot(g_vptr, kpi::kSlotBlkReportEjectability, blk_reportEjectability);
    set_vslot(g_vptr, kpi::kSlotBlkReportLockability, blk_reportLockability);
    set_vslot(g_vptr, kpi::kSlotBlkReportMaxValidBlock, blk_reportMaxValidBlock);
    set_vslot(g_vptr, kpi::kSlotBlkReportMediaState, blk_reportMediaState);
    set_vslot(g_vptr, kpi::kSlotBlkReportPollRequirements, blk_reportPollRequirements);
    set_vslot(g_vptr, kpi::kSlotBlkReportRemovability, blk_reportRemovability);
    set_vslot(g_vptr, kpi::kSlotBlkReportWriteProtection, blk_reportWriteProtection);
    set_vslot(g_vptr, kpi::kSlotBlkGetWriteCacheState, blk_getWriteCacheState);
    set_vslot(g_vptr, kpi::kSlotBlkSetWriteCacheState, blk_setWriteCacheState);
    set_vslot(g_vptr, kpi::kSlotBlkDoAsyncReadWrite, blk_doAsyncReadWrite);
    set_vslot(g_vptr, kpi::kSlotBlkDoSynchronize, blk_doSynchronize);
    g_meta_ready = true;
    return true;
}

static void dict_set_str_local(OSDictionary *d, const char *key, const char *val) noexcept {
    if (!d || !val || !val[0]) return;
    if (OSObject *s = kpi_OSString_withCString(val)) {
        kpi_OSDictionary_setObject(d, key, s);
        kpi_OSObject_release(s);
    }
}

static void dict_set_num_local(OSDictionary *d, const char *key, uint64_t val, uint32_t bits) noexcept {
    if (!d) return;
    if (OSObject *n = kpi_OSNumber_withNumber(val, bits)) {
        kpi_OSDictionary_setObject(d, key, n);
        kpi_OSObject_release(n);
    }
}

static void set_u64_data_prop(IOService *svc, const char *key, uint64_t val) noexcept {
    if (!svc) return;
    if (OSData *d = kpi_OSData_withBytes(&val, sizeof(val))) {
        kpi_IORegistryEntry_setPropObj(svc, key, reinterpret_cast<OSObject *>(d));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(d));
    }
}

/* Publish a permanent AppleSDXC -> AppleSDXCSlot parent hierarchy so macOS System Information
 * (SPCardReaderReporter: Hardware -> Card Reader) recognizes the Pi 5's built-in microSD reader
 * even when the slot is empty.
 *
 * Safety:
 *  - PectinPi5SDXC (AppleSDXC subclass, IOService vtable) IS registerService()d so
 *    IOServiceMatching("AppleSDXC") finds it; zero kexts match IOProviderClass=AppleSDXC.
 *  - PectinPi5SDXCSlot (AppleSDXCSlot subclass, IOService vtable) is NEVER registerService()d:
 *    SPCardReaderReporter walks children directly via IORegistryEntryCreateIterator, so stock
 *    AppleSDXCBlockStorageDevice (IOProviderClass=AppleSDXCSlot) can never match or cast it. */
static void ensure_reader_nodes() noexcept {
    if (g_reader_ready) return;
    g_reader_ready = true;

    const int krc = kpi_OSKextLoadKextWithIdentifier("com.apple.driver.AppleSDXC");
    const bool has_sdxc = (krc == 0) &&
                          (*reinterpret_cast<const volatile uint64_t *>(&kpi_gMetaClass_AppleSDXC) != 0ULL) &&
                          (*reinterpret_cast<const volatile uint64_t *>(&kpi_gMetaClass_AppleSDXCSlot) != 0ULL);
    if (!has_sdxc) {
        klog("[pectin:sd] AppleSDXC kext load rc=0x%x -> skipping native Card Reader profiler nodes\n", krc);
        return;
    }

    void *mod = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    const bool ok = g_sdxc_meta.init("PectinPi5SDXC", &kpi_gMetaClass_AppleSDXC, kInstanceSize, mc_alloc) &&
                    g_slot_meta.init("PectinPi5SDXCSlot", &kpi_gMetaClass_AppleSDXCSlot, kInstanceSize, mc_alloc);
    if (mod) kpi_OSMetaClass_postModLoad(mod);
    if (!ok) {
        klog("[pectin:sd] failed to init AppleSDXC/AppleSDXCSlot metaclasses\n");
        return;
    }

    g_sdxc_vptr = clone_vtable(kpi_vtable_IOService, kpi::kVtableSlotsIOService);
    g_slot_vptr = clone_vtable(kpi_vtable_IOService, kpi::kVtableSlotsIOService);
    void *ctrl_obj = kpi_IOMallocData(kInstanceSize);
    void *slot_obj = kpi_IOMallocData(kInstanceSize);
    if (!g_sdxc_vptr || !g_slot_vptr || !ctrl_obj || !slot_obj) {
        klog("[pectin:sd] out of memory allocating AppleSDXC reader nodes\n");
        return;
    }
    set_vslot(g_sdxc_vptr, kpi::kSlotDtorD1, dtor_noop);
    set_vslot(g_sdxc_vptr, kpi::kSlotDtorD0, dtor_noop);
    set_vslot(g_sdxc_vptr, kpi::kSlotGetMetaClass, sdxc_getMetaClass);
    set_vslot(g_slot_vptr, kpi::kSlotDtorD1, dtor_noop);
    set_vslot(g_slot_vptr, kpi::kSlotDtorD0, dtor_noop);
    set_vslot(g_slot_vptr, kpi::kSlotGetMetaClass, slot_getMetaClass);

    IOService *resources = kpi_IOService_getResourceService();
    if (!resources) return;

    mem_zero(ctrl_obj, kInstanceSize);
    auto *ctrl = static_cast<IOService *>(ctrl_obj);
    kpi_IOService_ctor(ctrl, g_sdxc_meta.as_meta());
    install_vptr(ctrl, g_sdxc_vptr);
    kpi_OSMetaClass_instanceConstructed(g_sdxc_meta.as_meta());
    if (!kpi_IOService_init(ctrl, nullptr)) return;

    kpi_IORegistryEntry_setName(ctrl, "AppleSDXC", nullptr);
    kpi_IORegistryEntry_setPropStr(ctrl, "IOClass", "PectinPi5SDXC");
    if (OSDictionary *proto = kpi_OSDictionary_withCapacity(2u)) {
        dict_set_str_local(proto, "Physical Interconnect", "Secure Digital");
        dict_set_str_local(proto, "Physical Interconnect Location", "Internal");
        kpi_IORegistryEntry_setPropObj(ctrl, "Protocol Characteristics", reinterpret_cast<OSObject *>(proto));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(proto));
    }
    /* SPCardReaderController reads vendor-id/device-id/revision-id as 64-bit values from NSData
     * (`ldr x9, [x0]`, formatted "0x%04lx"), so 8-byte OSData avoids upper-32-bit garbage. */
    pectin::mbox::Telemetry tel{};
    pectin::mbox::query_telemetry(tel);
    set_u64_data_prop(ctrl, "vendor-id", 0x14e4ULL);                     /* Broadcom */
    set_u64_data_prop(ctrl, "device-id", 0x2712ULL);                     /* BCM2712 */
    set_u64_data_prop(ctrl, "revision-id", static_cast<uint64_t>(tel.board_rev & 0xFu));

    if (!kpi_IOService_attach(ctrl, resources)) return;
    kpi_IOService_start(ctrl, resources);

    mem_zero(slot_obj, kInstanceSize);
    auto *slot = static_cast<IOService *>(slot_obj);
    kpi_IOService_ctor(slot, g_slot_meta.as_meta());
    install_vptr(slot, g_slot_vptr);
    kpi_OSMetaClass_instanceConstructed(g_slot_meta.as_meta());
    if (!kpi_IOService_init(slot, nullptr)) return;

    kpi_IORegistryEntry_setName(slot, "AppleSDXCSlot", nullptr);
    kpi_IORegistryEntry_setPropStr(slot, "IOClass", "PectinPi5SDXCSlot");
    kpi_IORegistryEntry_setPropBool(slot, "Card Present", false);
    if (!kpi_IOService_attach(slot, ctrl)) return;
    kpi_IOService_start(slot, ctrl);
    /* Intentionally DO NOT call registerService(slot): AppleSDXCBlockStorageDevice matches it. */

    g_ctl.sdxc_ctrl = ctrl;
    g_ctl.sdxc_slot = slot;
    kpi_IOService_registerService(ctrl, 0u);
    klog("[pectin:sd] Registered native AppleSDXC/AppleSDXCSlot card reader (vendor=0x14e4 device=0x2712)\n");
}


namespace {

/* Update AppleSDXCSlot "Card Present" and "Card Characteristics" from live hardware registers.
 * Must be called outside g_ctl.lock (allocates IOKit OSDictionary/OSString/OSNumber objects). */
void update_slot_card_properties(bool present) noexcept {
    IOService *slot = g_ctl.sdxc_slot;
    if (!slot) return;

    if (!present) {
        kpi_IORegistryEntry_setPropBool(slot, "Card Present", false);
        if (OSDictionary *empty = kpi_OSDictionary_withCapacity(1u)) {
            kpi_IORegistryEntry_setPropObj(slot, "Card Characteristics", reinterpret_cast<OSObject *>(empty));
            kpi_OSObject_release(reinterpret_cast<const OSObject *>(empty));
        }
        return;
    }

    uint32_t cid[4]{};
    uint8_t scr[8]{};
    bool has_scr = false;
    bool sdhc = false;
    uint8_t speed_class = 0u;
    uint64_t cap_bytes = 0ULL;

    kpi_IOLockLock(g_ctl.lock);
    for (uint32_t i = 0; i < 4u; ++i) cid[i] = g_ctl.cid[i];
    for (uint32_t i = 0; i < 8u; ++i) scr[i] = g_ctl.scr[i];
    has_scr = g_ctl.has_scr;
    sdhc = g_ctl.sdhc;
    speed_class = g_ctl.speed_class;
    cap_bytes = g_ctl.capacity_bytes;
    kpi_IOLockUnlock(g_ctl.lock);

    const auto decoded = decode_cid(cid);
    const auto *card_type = pectin_sdhci_card_type(cap_bytes, sdhc);
    const auto *pnm = decoded.name, *prv = decoded.revision, *mdt_str = decoded.date;
    const auto mid = decoded.manufacturer;
    const auto oid16 = decoded.application;
    const auto psn = decoded.serial;
    const bool has_application = oid16 != 0;

    if (OSDictionary *cc = kpi_OSDictionary_withCapacity(10u)) {
        dict_set_str_local(cc, "Card Type", card_type);
        if (speed_class >= 1u && speed_class <= 4u) {
            dict_set_num_local(cc, "Speed Class", speed_class, 64u);
        }
        dict_set_str_local(cc, "Product Name", pnm);
        /* SPCardReaderReporter decodes "Application ID" via [val intValue], byte-swapping the
         * low 16 bits into a 2-byte ASCII prefix (e.g. 0x5344 -> "SD") prepended to Product Name.
         * Publish it as a 16-bit OSNumber only when both CID OID bytes are printable ASCII so
         * non-ASCII/zero OIDs can never introduce NUL bytes into the serialized string. */
        if (has_application) {
            dict_set_num_local(cc, "Application ID", oid16, 16u);
        }
        dict_set_num_local(cc, "Manufacturer ID", mid, 64u);
        dict_set_str_local(cc, "Manufacturing Date", mdt_str);
        dict_set_str_local(cc, "Product Revision Level", prv);
        if (has_scr) {
            dict_set_str_local(cc, "Specification Version", decode_sd_spec_version(scr));
        }
        dict_set_num_local(cc, "Serial Number", psn, 32u);
        kpi_IORegistryEntry_setPropObj(slot, "Card Characteristics", reinterpret_cast<OSObject *>(cc));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(cc));
    }
    kpi_IORegistryEntry_setPropBool(slot, "Card Present", true);
}
}  // namespace

static bool publish_block_device() noexcept;
static void unpublish_block_device(const char *reason) noexcept;

static constexpr SlotOps kSlotOps{
    card_physically_present_fast,
    card_physically_absent_fast,
    [](uint32_t ms) noexcept { kpi_IOSleep(ms); },
    [](bool retry) noexcept {
        if (retry) klog("[pectin:sd] Hot-plug: retrying card init after 300 ms settle...\n");
        else klog("[pectin:sd] Hot-plug: SD card inserted -> initializing...\n");
    },
    []() noexcept {
        kpi_IOLockLock(g_ctl.lock);
        g_ctl.is_root_card = false;
        __atomic_store_n(&g_ctl.ejected, false, __ATOMIC_RELEASE);
        reset_card_health_locked();
    },
    [](bool online) noexcept {
        __atomic_store_n(&g_ctl.online, online, __ATOMIC_RELEASE);
        kpi_IOLockUnlock(g_ctl.lock);
    },
};

/* Background SD_CDET_N hot-plug monitor started after IOFindBSDRoot finishes.
 * Watches gio_aon pin 5 (active-low with pull-up) every 250 ms; debounces insertion and removal,
 * brings cards up at full UHS-I/ADMA2 speed, publishes a fresh IOBlockStorageDevice on insert,
 * and cleanly cuts power + terminates the service on physical removal. */
static void hotplug_monitor_thread(void *) {
    bool card_in = __atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE) ||
                   __atomic_load_n(&g_ctl.ejected, __ATOMIC_ACQUIRE);
    bool failed_insert = false;
    klog("[pectin:sd] hot-plug monitor started (SD_CDET_N active-low, %s, initial=%s)\n",
         g_ctl.irq_enabled ? "IRQ-driven" : "250ms poll", card_in ? "inserted" : "empty");

    for (;;) {
        if (g_ctl.irq_enabled && g_ctl.irq_lock) {
            const bool irq = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(g_ctl.irq_lock);
            int ws = 0;
            if (g_ctl.cd_pending) {
                g_ctl.cd_pending = false;
            } else {
                uint64_t delta = 0;
                kpi_nanoseconds_to_absolutetime(60000000000ULL, &delta);
                ws = kpi_assert_wait_deadline(&g_ctl.cd_chan, kThreadUnint, kpi_mach_absolute_time() + delta);
            }
            kpi_IOSimpleLockUnlock(g_ctl.irq_lock);
            kpi_ml_set_interrupts_enabled(irq);
            if (ws == kThreadWaiting) (void)kpi_thread_block(nullptr);
        } else {
            kpi_IOSleep(250u);
        }

        const auto action = pectin_sdhci_hotplug(&kSlotOps, &kCard, card_in, failed_insert);
        if (action == Hotplug::Publish || action == Hotplug::Failed) {
            const bool init_ok = action == Hotplug::Publish;

            if (init_ok) {
                if (publish_block_device()) {
                    card_in = true;
                    failed_insert = false;
                } else {
                    unpublish_block_device("publish failed");
                    failed_insert = true;
                }
            } else {
                klog("[pectin:sd] Hot-plug: card init failed -> waiting for removal\n");
                failed_insert = true;
            }
            continue;
        }

        if (action == Hotplug::Remove || action == Hotplug::ClearFailure) {
            const bool had_card = action == Hotplug::Remove;
            card_in = false;
            failed_insert = false;
            if (had_card) {
                unpublish_block_device("card removed");
            } else {
                klog("[pectin:sd] Hot-plug: unreadable card removed -> slot ready\n");
            }
        }
    }
}

bool register_service() noexcept {
    if (g_ctl.hw_ready) return __atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE);
    int enable = 1;
    if (kpi_PE_parse_boot_argn("pectin_sdhci", &enable, sizeof(enable)) && enable == 0) {
        klog("[pectin:sd] disabled (pectin_sdhci=0)\n");
        return false;
    }

    g_ctl.lock = kpi_IOLockAlloc();
    if (!g_ctl.lock || !setup_dma_buffers()) {
        klog("[pectin:sd] failed to allocate lock/DMA buffers\n");
        return false;
    }
    if (!g_ctl.mmio.map(kSdhciPhys, 0x1000u)) {
        klog("[pectin:sd] failed to map SDHCI MMIO @ 0x%llx\n",
             static_cast<unsigned long long>(kSdhciPhys));
        return false;
    }
    if (!g_ctl.gio_aon.map(kGioAonPhys, 0x1000u)) {
        klog("[pectin:sd] warning: failed to map gio_aon @ 0x%llx (1.8V UHS disabled)\n",
             static_cast<unsigned long long>(kGioAonPhys));
    }
    if (!g_ctl.pinctrl_aon.map(kPinctrlAonPhys, 0x20u)) {
        klog("[pectin:sd] warning: failed to map pinctrl_aon @ 0x%llx (CD pull-up not applied)\n",
             static_cast<unsigned long long>(kPinctrlAonPhys));
    }
    g_ctl.hw_ready = true;
    ensure_reader_nodes();

    kpi_IOLockLock(g_ctl.lock);
    reset_card_health_locked();
    const bool ok = detect_card() != CardDetect::Absent && pectin_sdhci_initialize(&kCard);
    if (!ok) {
        power_off_slot_locked();
        kpi_IOLockUnlock(g_ctl.lock);
        return false;
    }
    __atomic_store_n(&g_ctl.online, true, __ATOMIC_RELEASE);

    int repair_arg = 0;
    const bool requested = kpi_PE_parse_boot_argn("pectin_gpt_repair", &repair_arg, sizeof repair_arg) &&
                           repair_arg == 1;
    card::Repair result;
    const auto root = bootdev::recorded_gpt_uuid();
    const auto disk = card::pectin_sdhci_inspect(&kCard, g_ctl.capacity.blocks(), g_ctl.block_count,
                                                 requested, &result, root, card::copy_header);
    if (requested) klog("[pectin:sd] partition header repair %s\n",
                        result == card::Repair::Written ? "written" :
                        result == card::Repair::Failed ? "write failed" : "refused");
    kpi_IOLockUnlock(g_ctl.lock);

    /* Only the startup disk is published before IOFindBSDRoot (boot_device.hpp): the card holding
     * the partition recorded on the boot partition, or without a record an APFS card when the
     * firmware booted from the SD card. Any other card (including one with macOS on it while the
     * Pi booted from USB) is a data card published after root, so it never takes the startup
     * disk's BSD unit. */
    if (!bootdev::publish_sd_before_root(disk.hasApfs, disk.hasRoot)) {
        g_ctl.is_root_card = false;
        g_ctl.publish_deferred = true;
        klog("[pectin:sd] card is not the startup disk -> publishing it after the root device is "
             "resolved\n");
        return true;
    }
    g_ctl.is_root_card = true;
    klog("[pectin:sd] card holds the startup partition -> publishing now (root candidate)\n");
    return publish_block_device();
}

static bool publish_block_device() noexcept {
    if (!ensure_meta()) return false;
    if (__atomic_load_n(&g_ctl.active_svc, __ATOMIC_ACQUIRE) != nullptr) return true;

    void *obj = kpi_IOMallocData(kInstanceSize);
    if (!obj) {
        klog("[pectin:sd] failed to allocate IOBlockStorageDevice instance\n");
        return false;
    }
    mem_zero(obj, kInstanceSize);

    kpi_IOBlockStorageDevice_ctor(obj, g_meta.as_meta());
    install_vptr(obj, g_vptr);
    kpi_OSMetaClass_instanceConstructed(g_meta.as_meta());

    if (!kpi_IOBlockStorageDevice_init(obj, nullptr)) {
        klog("[pectin:sd] IOBlockStorageDevice::init failed\n");
        kpi_IOFreeData(obj, kInstanceSize);
        return false;
    }

    const uint32_t new_gen = ++g_ctl.next_gen;
    __atomic_store_n(instance_gen_ref(obj), new_gen, __ATOMIC_RELEASE);

    auto *svc = static_cast<IOService *>(obj);
    kpi_IORegistryEntry_setName(svc, "PectinPi5SDHCI", nullptr);
    kpi_IORegistryEntry_setPropStr(svc, "IOClass", "PectinPi5SDHCI");
    kpi_IORegistryEntry_setPropU64(svc, "IOMaximumByteCountRead", g_ctl.capacity.bytes, 64u);
    kpi_IORegistryEntry_setPropU64(svc, "IOMaximumByteCountWrite", g_ctl.capacity.bytes, 64u);
    kpi_IORegistryEntry_setPropU64(svc, "IOMaximumBlockCountRead", g_ctl.capacity.blocks(), 64u);
    kpi_IORegistryEntry_setPropU64(svc, "IOMaximumBlockCountWrite", g_ctl.capacity.blocks(), 64u);

    /* Card identity from its CID register: PNM (5-char product name), PRV (n.m), PSN (32-bit
     * serial). RESP[119:0] holds CID[127:8], so CID bit b sits at RESP bit b-8:
     * PNM = CID[103:64] = resp[2] (4 chars, MSB first) + resp[1][31:24]; PRV = resp[1][23:16];
     * PSN = CID[55:24] = resp[1][15:0]:resp[0][31:16]. No "Vendor Name": the SD card
     * manufacturer ID (MID) has no public name table. An SD card is flash -> "Solid State". */
    CardIdentity &identity = instance_identity(obj);
    char psn[11] = {};
    {
        const auto decoded = decode_cid(g_ctl.cid);
        __builtin_memcpy(identity.name, decoded.name, sizeof identity.name);
        __builtin_memcpy(identity.revision, decoded.revision, sizeof identity.revision);
        pectin_sdhci_serial(psn, decoded.serial);
        format_transport(identity.transport, g_ctl.mode_name, g_ctl.active_mhz, g_ctl.use_adma2);
    }
    storage_props::publish(svc, {nullptr, identity.name, identity.revision, psn, "Solid State", "Secure Digital",
                                 g_ctl.is_root_card ? "Internal" : "External"});
    if (!g_ctl.is_root_card) {
        if (OSDictionary *icon = kpi_OSDictionary_withCapacity(2u)) {
            dict_set_str_local(icon, "CFBundleIdentifier", "com.apple.iokit.IOSCSIArchitectureModelFamily");
            dict_set_str_local(icon, "IOBundleResourceFile", "SD.icns");
            kpi_IORegistryEntry_setPropObj(svc, "IOMediaIcon", reinterpret_cast<OSObject *>(icon));
            kpi_OSObject_release(reinterpret_cast<const OSObject *>(icon));
        }
    }

    update_slot_card_properties(true);

    IOService *parent = g_ctl.sdxc_slot ? g_ctl.sdxc_slot : kpi_IOService_getResourceService();
    if (!parent || !kpi_IOService_attach(svc, parent)) {
        klog("[pectin:sd] attach to parent failed\n");
        update_slot_card_properties(false);
        kpi_IOFreeData(obj, kInstanceSize);
        return false;
    }

    kpi_IOLockLock(g_ctl.lock);
    __atomic_store_n(&g_ctl.active_svc, obj, __ATOMIC_RELEASE);
    __atomic_store_n(&g_ctl.active_gen, new_gen, __ATOMIC_RELEASE);
    kpi_IOLockUnlock(g_ctl.lock);

    kpi_IOService_start(svc, parent);
    kpi_IOService_registerService(svc, 0u);
    if (g_ctl.is_root_card) nvstore::on_startup_disk_attached();
    klog("[pectin:sd] Registered IOBlockStorageDevice gen=%u '%s' (%llu MiB, %s, ro=%d)\n",
         new_gen, identity.name,
         static_cast<unsigned long long>(g_ctl.capacity_bytes / (1024ULL * 1024ULL)),
         g_ctl.is_root_card ? "internal" : "external", g_ctl.read_only ? 1 : 0);
    return true;
}

static void unpublish_block_device(const char *reason) noexcept {
    void *old = nullptr;
    kpi_IOLockLock(g_ctl.lock);
    __atomic_store_n(&g_ctl.online, false, __ATOMIC_RELEASE);
    __atomic_store_n(&g_ctl.ejected, false, __ATOMIC_RELEASE);
    __atomic_store_n(&g_ctl.active_gen, 0u, __ATOMIC_RELEASE);
    old = __atomic_exchange_n(&g_ctl.active_svc, static_cast<void *>(nullptr), __ATOMIC_ACQ_REL);
    if (old) {
        __atomic_store_n(instance_gen_ref(old), 0u, __ATOMIC_RELEASE);
    }
    power_off_slot_locked();
    g_ctl.block_count = 0ULL;
    g_ctl.capacity_bytes = 0ULL;
    g_ctl.rca = 0u;
    g_ctl.has_scr = false;
    g_ctl.speed_class = 0u;
    for (uint32_t i = 0; i < 4u; ++i) g_ctl.cid[i] = 0u;
    for (uint32_t i = 0; i < 8u; ++i) g_ctl.scr[i] = 0u;
    kpi_IOLockUnlock(g_ctl.lock);

    update_slot_card_properties(false);
    if (old) {
        kpi_IOService_terminate(static_cast<IOService *>(old), 0u);
    }
    klog("[pectin:sd] Unmounted SD slot (%s) -> powered off\n", reason ? reason : "removed");
}

void root_device_resolved() noexcept {
    __atomic_store_n(&g_ctl.root_resolved, true, __ATOMIC_SEQ_CST);
    if (__atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE) && g_ctl.publish_deferred) {
        g_ctl.publish_deferred = false;
        klog("[pectin:sd] root device resolved -> publishing boot-inserted SD card now\n");
        (void)publish_block_device();
    }

    setup_sdhci_irq();
    int hp = 1;
    kpi_PE_parse_boot_argn("pectin_sdhci_hotplug", &hp, sizeof(hp));
    if (!hp || !g_ctl.hw_ready || g_ctl.is_root_card) return;
    if (!g_ctl.cd_enabled || !g_ctl.cd_pulled_up || !g_ctl.gio_aon.valid()) {
        klog("[pectin:sd] hot-plug monitor disabled (cd_en=%d pullup=%d gio=%d)\n",
             g_ctl.cd_enabled ? 1 : 0, g_ctl.cd_pulled_up ? 1 : 0, g_ctl.gio_aon.valid() ? 1 : 0);
        return;
    }
    if (!__atomic_exchange_n(&g_ctl.monitor_started, true, __ATOMIC_ACQ_REL)) {
        kpi_IOCreateThread(hotplug_monitor_thread, nullptr);
    }
}

bool is_online() noexcept { return __atomic_load_n(&g_ctl.online, __ATOMIC_ACQUIRE); }

using storage::RawDiskRef;

static bool live_card(uint32_t generation) noexcept {
    return generation && generation == __atomic_load_n(&g_ctl.active_gen, __ATOMIC_ACQUIRE) &&
           g_ctl.is_root_card && !g_ctl.read_only && is_online() &&
           !__atomic_load_n(&g_ctl.ejected, __ATOMIC_ACQUIRE) &&
           !(g_ctl.cd_enabled && card_physically_absent_fast());
}

bool raw_disk_for_provider(const IORegistryEntry *provider, RawDiskRef &ref) noexcept {
    if (!provider || !g_ctl.lock) return false;
    platform::ScopedIoLock guard(g_ctl.lock);
    const auto generation = __atomic_load_n(&g_ctl.active_gen, __ATOMIC_ACQUIRE);
    if (provider != __atomic_load_n(&g_ctl.active_svc, __ATOMIC_ACQUIRE) || !live_card(generation)) return false;
    ref = {0, generation, kBlockSize, g_ctl.block_count, 0, 0};
    return true;
}

static bool raw_io(const RawDiskRef &ref, uint64_t lba, uint32_t n,
                   void *output, const void *input) noexcept {
    if (!g_ctl.lock || !n || (!output && !input)) return false;
    platform::ScopedIoLock guard(g_ctl.lock);
    if (!live_card(ref.attach_gen) || lba >= g_ctl.block_count || n > g_ctl.block_count - lba) return false;
    // A full keystore slot can exceed the programmed-I/O buffer.
    struct Raw {
        uint32_t generation;
        void *output;
        const void *input;
    } raw{ref.attach_gen, output, input};
    const Io io{
        &raw, nullptr,
        [](void *ctx) noexcept { return live_card(static_cast<Raw *>(ctx)->generation); },
        nullptr,
        [](void *ctx, uint64_t offset, uint64_t bytes) noexcept {
            const auto &r = *static_cast<Raw *>(ctx);
            if (r.input) mem_copy(g_ctl.bounce, static_cast<const uint8_t *>(r.input) + offset, bytes);
            else mem_copy(static_cast<uint8_t *>(r.output) + offset, g_ctl.bounce, bytes);
            return true;
        },
    };
    return pectin_sdhci_issue(&kCard, lba, n, g_ctl.capacity.blocks(), input != nullptr, &io).complete;
}

bool raw_read(const RawDiskRef &ref, uint64_t lba, uint32_t n, void *data) noexcept {
    return raw_io(ref, lba, n, data, nullptr);
}

bool raw_write(const RawDiskRef &ref, uint64_t lba, uint32_t n, const void *data) noexcept {
    return raw_io(ref, lba, n, nullptr, data);
}

bool raw_sync_cache(const RawDiskRef &ref) noexcept {
    // No write cache is enabled. Both transfer paths wait for data inhibit to clear.
    if (!g_ctl.lock) return false;
    platform::ScopedIoLock guard(g_ctl.lock);
    return live_card(ref.attach_gen) && wait_inhibit(0x02u, 1000u);
}

}  // namespace pectin::sdhci
