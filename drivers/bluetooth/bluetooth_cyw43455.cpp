/* Raspberry Pi 5 (BCM2712) onboard Bluetooth (Broadcom/Infineon CYW43455)
 * H4 UART driver for macOS 27.2.1.
 */

#include "bluetooth_cyw43455.hpp"
#include "../../crates/driver-bluetooth/native/h4.hpp"
#include "../../crates/kernel-runtime/native/vmm_identity.hpp"
#include "../serial/stream.hpp"
#include "eth_rp1_macb.hpp"
#include "platform.hpp"
#include "radio_boot_data.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"

namespace pectin::bt {

namespace {

/* --------------------------------------------------------------------------
 * BCM2712 Bluetooth Hardware Addresses (verified from bcm2712-rpi-5-b.dtb)
 * -------------------------------------------------------------------------- */
inline constexpr uint64_t kPinctrlPhys = 0x107d504100ULL;
inline constexpr uint64_t kGioPhys     = 0x107d508500ULL;
inline constexpr uint64_t kUartaPhys   = 0x107d50c000ULL;

/* brcmstb-gpio bank 0 registers (BT_ON = GPIO 29, active HIGH) */
inline constexpr uint32_t kGioOden  = 0x00u;
inline constexpr uint32_t kGioData  = 0x04u;
inline constexpr uint32_t kGioIodir = 0x08u; /* 0 = output, 1 = input */
inline constexpr uint32_t kBtOnBit  = 1u << 29;

/* BCM7271 / 16550A UART registers (reg-shift = 2, 32-bit access) */
inline constexpr uint32_t kUartIerDlh    = 0x04u;
inline constexpr uint32_t kUartLsr       = 0x14u;
inline constexpr uint32_t kUartMsr       = 0x18u;

inline constexpr uint32_t kLsrDr         = 0x01u;
inline constexpr uint32_t kLsrThre       = 0x20u;
[[maybe_unused]] inline constexpr uint32_t kLsrTemt       = 0x40u;
inline constexpr uint32_t kIerErbi       = 0x01u; /* RX data available / character timeout */
inline constexpr uint32_t kIerEtbei      = 0x02u; /* TX holding register empty */
inline constexpr unsigned kUartaIntId    = 308u;  /* BCM2712 UARTA GIC SPI 276 */

using namespace pectin::serial;

/* Dynamic ring buffer capacities (allocated via IOMallocData to keep static RW tiny) */
inline constexpr uint32_t kRxRingSize = 16384u;
inline constexpr uint32_t kTxRingSize = 8192u;

/* --------------------------------------------------------------------------
 * Driver state (dynamically allocated; static RW holds only pointers/meta)
 * -------------------------------------------------------------------------- */
struct alignas(8) BtUartService {
    uint8_t base[256]; /* sizeof(IORS232SerialStreamSync) == 152 */
    IOLock *lock;
    MmioRegion pinctrl;
    MmioRegion gio;
    MmioRegion uarta;

    uint8_t *rx_buf;
    uint32_t rx_head;
    uint32_t rx_tail;
    uint32_t rx_count;

    uint8_t *tx_buf;
    uint32_t tx_head;
    uint32_t tx_tail;
    uint32_t tx_count;

    uint32_t port_state;
    PortSession session;
    bool is_bluetool;
    bool hw_ready;
    bool irq_enabled;
    bool irq_pending;
    IOSimpleLock *irq_lock;
    IOService *irq_nub;

    /* BlueTool H4 command assembler (used only while proc_selfname() == "BlueTool") */
    uint8_t bt_cmd[264];
    uint32_t bt_cmd_len;

    /* Both follow the wire, not the port. The chip does not know when /dev/cu.BLTH
     * is closed, so opening or closing it can fall into the middle of a packet. */
    H4Receive receiver;
    H4Commands sent;
    uint64_t last_rx_us;
    bool rx_deliver; /* the port was open when the packet being received began */

    ChipReports reports;

    /* IOLockSleep wait channels */
    uint32_t acquire_chan;
    uint32_t state_chan;
    uint32_t rx_chan;
    uint32_t tx_chan;
    uint32_t worker_chan;

    uint64_t total_tx_bytes;
    uint64_t total_rx_bytes;
};

CustomMetaClass g_bt_meta{};
uint64_t *g_bt_vptr = nullptr;
BtUartService *g_bt = nullptr;

/* --------------------------------------------------------------------------
 * Low-level BCM2712 pinctrl, GIO, and 16550A uarta helpers
 * -------------------------------------------------------------------------- */
void rwm32(const MmioRegion &r, uint32_t off, uint32_t mask, uint32_t val) noexcept {
    const uint32_t cur = r.rd32(off);
    r.wr32(off, (cur & ~mask) | (val & mask));
}

void configure_pinctrl(const MmioRegion &pinctrl, bool is_d0) noexcept {
    if (is_d0) {
        /* BCM2712 D0 (Pi 5 rev 1.1+):
         *   mux reg 2 (+0x08): GPIO 24..27 (bits 0..15) -> fsel=4 (uart0); GPIO 29 (bits 20..23) -> 0 (gpio)
         *   pad reg 5 (+0x14): GPIO 24 (12..13)=NONE(0), 25 (14..15)=UP(2), 26 (16..17)=NONE(0), 27 (18..19)=UP(2) */
        rwm32(pinctrl, 0x08u, 0x00f0ffffu, 0x00004444u);
        rwm32(pinctrl, 0x14u, 0x000ff000u, (0u << 12) | (2u << 14) | (0u << 16) | (2u << 18));
    } else {
        /* BCM2712 C0 (Pi 5 rev 1.0):
         *   mux reg 3 (+0x0c): GPIO 24 (0..3)=3 (uart0), 25..27 (4..15)=4 (uart0), 29 (20..23)=0 (gpio)
         *   pad reg 9 (+0x24): GPIO 24 (2..3)=NONE(0), 25 (4..5)=UP(2), 26 (6..7)=NONE(0), 27 (8..9)=UP(2) */
        rwm32(pinctrl, 0x0cu, 0x00f0ffffu, 0x00004443u);
        rwm32(pinctrl, 0x24u, 0x000003fcu, (0u << 2) | (2u << 4) | (0u << 6) | (2u << 8));
    }
}

void power_cycle_cyw43455(const MmioRegion &gio) noexcept {
    /* Push-pull output on GPIO 29 (BT_ON, active HIGH): LOW 50 ms -> HIGH 150 ms */
    rwm32(gio, kGioOden, kBtOnBit, 0u);
    rwm32(gio, kGioData, kBtOnBit, 0u);
    rwm32(gio, kGioIodir, kBtOnBit, 0u);
    kpi_IOSleep(50u);
    rwm32(gio, kGioData, kBtOnBit, kBtOnBit);
    kpi_IOSleep(150u);
}

uint32_t boot_word(const void *ctx, uint32_t offset) noexcept {
    return static_cast<const MmioRegion *>(ctx)->rd32(offset);
}

bool map_hcd(MmioRegion &hcd) noexcept {
    IORegistryEntry *chosen = kpi_IOBSDRegistryEntryForDeviceTree("/chosen");
    if (!chosen) return false;
    OSObject *property = kpi_IORegistryEntry_copyProperty(chosen, "pi5-bluetooth-hcd");
    kpi_OSObject_release(reinterpret_cast<const OSObject *>(chosen));
    if (!property) return false;
    bool valid = false;
    if (kpi_OSMetaClassBase_metaCast(property, "OSData")) {
        const auto *data = reinterpret_cast<const OSData *>(property);
        valid = boot::valid_bluetooth_hcd_descriptor(
            static_cast<const uint8_t *>(kpi_OSData_getBytesNoCopy(data)), kpi_OSData_getLength(data));
    }
    kpi_OSObject_release(property);
    const HcdReservation image{boot::kBluetoothHcdPa, boot::kBluetoothHcdBytes, boot::kBluetoothHcdCrc32,
                               valid, kHostPageSize - 1};
    uint32_t crc;
    const auto map = [](void *ctx, const IoPages *pages, size_t bytes) noexcept {
        return static_cast<MmioRegion *>(ctx)->map_pages(*pages, bytes);
    };
    if (!pectin_bluetooth_map_hcd(image, &hcd, map, boot_word, &crc)) return false;
    klog("[pectin:bluetooth] HCD handoff verified (bytes=%u crc32=%08x)\n", boot::kBluetoothHcdBytes, crc);
    return true;
}

bool upload_cyw43455_firmware(const MmioRegion &uarta, const MmioRegion &hcd) noexcept {
    const BootController controller{
        &uarta,
        boot_word,
        [](const void *ctx, uint32_t offset, uint32_t value) noexcept {
            static_cast<const MmioRegion *>(ctx)->wr32(offset, value);
        },
        []() noexcept { return now_usec(); },
        [](uint32_t us) noexcept { udelay(us); },
        [](uint32_t ms) noexcept { kpi_IOSleep(ms); },
        [](const void *ctx, BootFailure failure) noexcept {
            const auto &uart = *static_cast<const MmioRegion *>(ctx);
            switch (failure) {
            case BootFailure::romReset:
                klog("[pectin:bluetooth] CYW43455 ROM HCI_Reset failed (LSR=0x%x MSR=0x%x)\n",
                     uart.rd32(kUartLsr), uart.rd32(kUartMsr));
                break;
            case BootFailure::minidriver:
                klog("[pectin:bluetooth] BCM_DOWNLOAD_MINIDRIVER (0xfc2e) failed\n");
                break;
            case BootFailure::firmwareReset:
                klog("[pectin:bluetooth] Post-firmware HCI_Reset failed at 115200\n");
                break;
            case BootFailure::operationalBaud:
                klog("[pectin:bluetooth] Failed to switch CYW43455 operational baud to 3000000\n");
                break;
            case BootFailure::verification:
                klog("[pectin:bluetooth] HCI_Reset verification failed at 3000000 baud\n");
                break;
            }
        },
        [](uint32_t baud) noexcept {
            klog("[pectin:bluetooth] CYW43455 ROM ready (download baud=%u)\n", baud);
        },
        [](uint32_t rec, uint32_t off) noexcept {
            klog("[pectin:bluetooth] HCD truncated at rec=%u off=%u\n", rec, off);
        },
        [](uint32_t rec, uint16_t op, uint8_t plen) noexcept {
            klog("[pectin:bluetooth] HCD record %u (op=0x%04x len=%u) failed\n", rec, op, plen);
        },
        [](uint32_t rec, uint8_t version, uint16_t rev, uint16_t mfr, uint16_t sub) noexcept {
            klog("[pectin:bluetooth] CYW43455 firmware live (%u records, %u B): HCI=0x%02x rev=0x%04x mfr=0x%04x LMP_sub=0x%04x\n",
                 rec, boot::kBluetoothHcdBytes, version, rev, mfr, sub);
        },
        [](const uint8_t *mac) noexcept {
            klog("[pectin:bluetooth] BD_ADDR=%02x:%02x:%02x:%02x:%02x:%02x\n",
                 mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]);
        },
    };
    if (!pectin_bluetooth_upload(&controller, &hcd, boot::kBluetoothHcdBytes)) return false;

    // Resolve board identity outside either Rust call. Mailbox transport has
    // its own Rust owner and may also fall through to the Ethernet driver.
    uint8_t mac[6] = {0x02u, 0x27u, 0x12u, 0x43u, 0x45u, 0x55u};
    const bool found = mbox::get_board_mac(mac) || eth::get_mac_address(mac);
    if (!pectin_bluetooth_finish(&controller, &mac, found)) return false;
    klog("[pectin:bluetooth] Operational 3,000,000 baud H4 link verified\n");
    return true;
}

/* --------------------------------------------------------------------------
 * Ring buffer helpers (caller holds g_bt->lock)
 * -------------------------------------------------------------------------- */
static_assert(kRxRingSize == 16384 && kTxRingSize == 8192);
static_assert(kLsrDr == 1 && kLsrThre == 32 && kIerErbi == 1 && kIerEtbei == 2);
static_assert(kPdSRxqEmpty == 0x00080000 && kPdSRxqHighWater == 0x00020000);
static_assert(kPdSRxqFull == 0x00010000 && kPdSRxEvent == 0x00100000);
static_assert(kPdSTxqEmpty == 0x04000000 && kPdSTxqLowWater == 0x02000000);
static_assert(kPdSTxqFull == 0x00800000 && kPdSTxqHighWater == 0x01000000 && kPdSTxBusy == 0x10000000);

static_assert(kPdSAcquired == 0x80000000 && kPdSActive == 0x40000000 && kPdSTxEnable == 0x20000000);
static_assert(kPdSTxEvent == 0x08000000 && kPdSRxEnable == 0x00400000);
static_assert(kPdRs232SDtr == 2 && kPdRs232SRts == 4 && kPdRs232SCts == 32);
static_assert(kPdRs232SCar == 64 && kPdRs232SDsr == 256);
static_assert(kPdEEoq == 0 && kPdEActive == 5 && kPdETxqSize == 11 && kPdERxqSize == 15);
static_assert(kPdETxqAvailable == 35 && kPdERxqAvailable == 39 && kPdETxqFlush == 40 && kPdERxqFlush == 47);
static_assert(kPdEDataRate == 51 && kPdERxDataRate == 55 && kPdEDataSize == 59 && kPdERxDataSize == 63);
static_assert(kPdEDataIntegrity == 67 && kPdERxDataIntegrity == 71 && kPdEDelay == 75 && kPdEDataLatency == 79);
static_assert(kPdEFlowControl == 83 && kPdEValidDataByte == 85);
static_assert(kPdRs232EXoffByte == 233 && kPdRs232EXonByte == 237);
static_assert(kPdRs232EStopBits == 243 && kPdRs232ERxStopBits == 247);

// The Rust serial methods borrow only the protected fields of the service.
static_assert(sizeof(BtUartService) == 1048 && alignof(BtUartService) == 8);
static_assert(offsetof(BtUartService, lock) == 256 && offsetof(BtUartService, uarta) == 296);
static_assert(offsetof(BtUartService, rx_buf) == 312 && offsetof(BtUartService, tx_buf) == 336);
static_assert(offsetof(BtUartService, port_state) == 356 && offsetof(BtUartService, session) == 360);
static_assert(offsetof(BtUartService, is_bluetool) == 388 && offsetof(BtUartService, irq_enabled) == 390);
static_assert(offsetof(BtUartService, irq_pending) == 391 && offsetof(BtUartService, irq_lock) == 392);
static_assert(offsetof(BtUartService, bt_cmd) == 408 && offsetof(BtUartService, bt_cmd_len) == 672);
static_assert(offsetof(BtUartService, receiver) == 676 && offsetof(BtUartService, sent) == 944);
static_assert(offsetof(BtUartService, last_rx_us) == 960 && offsetof(BtUartService, rx_deliver) == 968);
static_assert(offsetof(BtUartService, reports) == 972 && offsetof(BtUartService, acquire_chan) == 1008);
static_assert(offsetof(BtUartService, worker_chan) == 1024 && offsetof(BtUartService, total_tx_bytes) == 1032);
static_assert(offsetof(BtUartService, total_rx_bytes) == 1040);

int64_t uarta_relay(bool enable) noexcept {
    register uint64_t x0 __asm__("x0") = 0x77770008ULL;
    register uint64_t x1 __asm__("x1") = kUartaIntId;
    register uint64_t x2 __asm__("x2") = enable ? 1u : 0u;
    __asm__ volatile("hvc #0" : "+r"(x0) : "r"(x1), "r"(x2) : "memory");
    return static_cast<int64_t>(x0);
}

void bt_uarta_irq(OSObject *, void *ctx, IOService *, int) noexcept {
    auto *s = static_cast<BtUartService *>(ctx);
    if (!s || !s->irq_lock) return;
    kpi_IOSimpleLockLock(s->irq_lock);
    s->uarta.wr32(kUartIerDlh, 0x00u);
    s->irq_pending = true;
    (void)kpi_thread_wakeup_prim(&s->worker_chan, false, 0);
    kpi_IOSimpleLockUnlock(s->irq_lock);
}

void setup_uarta_irq(BtUartService *s) noexcept {
    s->irq_lock = kpi_IOSimpleLockAlloc();
    if (!s->irq_lock) return;
    IORegistryEntry *entry = kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/uarta");
    if (!entry) return;
    s->irq_nub = static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry, "IOService"));
    if (!s->irq_nub) {
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return;
    }
    auto *owner = reinterpret_cast<OSObject *>(s->irq_nub);
    if (kpi_IOService_registerInterrupt(s->irq_nub, 0, owner, bt_uarta_irq, s) != kIOReturnSuccess) return;
    if (kpi_IOService_enableInterrupt(s->irq_nub, 0) != kIOReturnSuccess || uarta_relay(true) != 0) {
        (void)kpi_IOService_unregisterInterrupt(s->irq_nub, 0);
        return;
    }
    s->irq_enabled = true;
    klog("[pectin:bluetooth] UARTA interrupt enabled (GIC INTID=%u)\n", kUartaIntId);
}

const OSMetaClass *bt_get_metaclass(void *) { return g_bt_meta.as_meta(); }
void bt_free(void *) {}
OSObject *bt_meta_alloc(const OSMetaClass *) { return reinterpret_cast<OSObject *>(g_bt); }

/* --------------------------------------------------------------------------
 * Async bringup thread (zero impact on IOFindBSDRoot / APFS mount latency)
 * -------------------------------------------------------------------------- */
void bt_bringup_thread(void *arg) {
    auto *s = static_cast<BtUartService *>(arg);
    MmioRegion hcd;
    if (!map_hcd(hcd)) {
        klog("[pectin:bluetooth] HCD handoff missing or invalid\n");
        return;
    }

    mbox::Telemetry tel{};
    mbox::query_telemetry(tel);
    const bool is_d0 = platform::pectin_board_is_d0(tel.board_rev);
    klog("[pectin:bluetooth] Bringing up CYW43455 Bluetooth (BCM2712 %s, board_rev=0x%x)\n",
         is_d0 ? "D0" : "C0", tel.board_rev);

    configure_pinctrl(s->pinctrl, is_d0);
    bool fw_ok = false;
    for (unsigned attempt = 0; attempt < 2u && !fw_ok; ++attempt) {
        power_cycle_cyw43455(s->gio);
        fw_ok = upload_cyw43455_firmware(s->uarta, hcd);
    }
    if (!fw_ok) {
        klog("[pectin:bluetooth] CYW43455 bringup failed; BLTH serial port not registered\n");
        return;
    }
    s->hw_ready = true;
    setup_uarta_irq(s);

    auto *svc = reinterpret_cast<IOService *>(s);
    IOService *resources = kpi_IOService_getResourceService();
    if (!resources || !kpi_IOService_attach(svc, resources)) {
        klog("[pectin:bluetooth] Failed to attach BLTH to IOResources\n");
        return;
    }

    /* Start UART RX/TX pump thread before publishing BLTH to IOSerialBSDClient */
    kpi_IOCreateThread(pectin_bluetooth_worker, s);
    kpi_IOService_registerService(svc, 0u);
    klog("[pectin:bluetooth] Registered IORS232SerialStreamSync 'BLTH' -> /dev/cu.BLTH ready\n");
}

}  // namespace

bool register_bluetooth() noexcept {
    if (g_bt) return true;

    pectin_runtime_enable_bluetooth();

    auto *s = static_cast<BtUartService *>(kpi_IOMallocData(sizeof(BtUartService)));
    if (!s) return false;
    mem_zero(s, sizeof(BtUartService));

    s->lock = kpi_IOLockAlloc();
    s->rx_buf = static_cast<uint8_t *>(kpi_IOMallocData(kRxRingSize));
    s->tx_buf = static_cast<uint8_t *>(kpi_IOMallocData(kTxRingSize));
    if (!s->lock || !s->rx_buf || !s->tx_buf) {
        klog("[pectin:bluetooth] Failed to allocate lock/ring buffers\n");
        return false;
    }

    if (!s->pinctrl.map(kPinctrlPhys, 0x40u) ||
        !s->gio.map(kGioPhys, 0x40u) ||
        !s->uarta.map(kUartaPhys, 0x40u)) {
        klog("[pectin:bluetooth] Failed to map BCM2712 pinctrl/gio/uarta MMIO\n");
        return false;
    }

    /* Register OSMetaClass synchronously during single-threaded bsd_init using
     * FairPlayIOKit (the host kext module), so postModLoad converts className
     * from raw C-string to OSSymbol* cleanly with zero concurrent kext-load races. */
    void *mod = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    const bool meta_ok = g_bt_meta.init("PectinPi5BluetoothUART",
                                        &kpi_gMetaClass_IORS232SerialStreamSync,
                                        static_cast<uint32_t>(sizeof(BtUartService)),
                                        bt_meta_alloc);
    kpi_OSMetaClass_postModLoad(mod);
    if (!meta_ok) {
        klog("[pectin:bluetooth] Failed to initialize OSMetaClass\n");
        return false;
    }

    g_bt_vptr = clone_vtable(kpi_vtable_IORS232SerialStreamSync,
                             kpi::kVtableSlotsIORS232SerialStreamSync);
    if (!g_bt_vptr) {
        klog("[pectin:bluetooth] Failed to clone IORS232SerialStreamSync vtable\n");
        return false;
    }

    set_vslot(g_bt_vptr, kpi::kSlotGetMetaClass, bt_get_metaclass);
    set_vslot(g_bt_vptr, kpi::kSlotFree, bt_free);
    set_vslot(g_bt_vptr, kpi::kSlotSerAttach, kpi_IOService_attach);
    set_vslot(g_bt_vptr, kpi::kSlotSerAcquirePort, pectin_bluetooth_acquire);
    set_vslot(g_bt_vptr, kpi::kSlotSerReleasePort, pectin_bluetooth_release);
    set_vslot(g_bt_vptr, kpi::kSlotSerSetState, pectin_bluetooth_set_state);
    set_vslot(g_bt_vptr, kpi::kSlotSerGetState, pectin_bluetooth_get_state);
    set_vslot(g_bt_vptr, kpi::kSlotSerWatchState, pectin_bluetooth_watch);
    set_vslot(g_bt_vptr, kpi::kSlotSerNextEvent, pectin_bluetooth_next);
    set_vslot(g_bt_vptr, kpi::kSlotSerExecuteEvent, pectin_bluetooth_execute);
    set_vslot(g_bt_vptr, kpi::kSlotSerRequestEvent, pectin_bluetooth_request);
    set_vslot(g_bt_vptr, kpi::kSlotSerEnqueueEvent, pectin_bluetooth_enqueue_event);
    set_vslot(g_bt_vptr, kpi::kSlotSerDequeueEvent, pectin_bluetooth_dequeue_event);
    set_vslot(g_bt_vptr, kpi::kSlotSerEnqueueData, pectin_bluetooth_enqueue);
    set_vslot(g_bt_vptr, kpi::kSlotSerDequeueData, pectin_bluetooth_dequeue);

    kpi_IORS232SerialStreamSync_ctor(s, g_bt_meta.as_meta());
    install_vptr(s, g_bt_vptr);
    kpi_OSMetaClass_instanceConstructed(g_bt_meta.as_meta());

    auto *svc = reinterpret_cast<IOService *>(s);
    if (!kpi_IOService_init(svc, nullptr)) {
        klog("[pectin:bluetooth] IOService::init failed\n");
        return false;
    }

    kpi_IORegistryEntry_setName(svc, "BLTH", nullptr);
    kpi_IORegistryEntry_setPropStr(svc, "IOTTYBaseName", "BLTH");
    kpi_IORegistryEntry_setPropStr(svc, "IOTTYSuffix", "");

    s->port_state = pectin_bluetooth_initialize(&s->session);

    g_bt = s;
    kpi_IOCreateThread(bt_bringup_thread, s);
    return true;
}

}  // namespace pectin::bt
