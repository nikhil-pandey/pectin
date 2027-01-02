/* Production-Grade RP1 Cadence GEM Gigabit Ethernet (en0) Driver
 * for macOS 27.2.1 on Raspberry Pi 5 / BCM2712 + RP1 + BCM54213PE.
 *
 * Architecture:
 *   - Direct RP1 Cadence GEM (rev 0x00070109 @ 0x1f00100000) 64-bit Scatter-Gather DMA
 *   - 512-slot RX ring with 2 KiB XNU mbuf clusters and 512 TX descriptors
 *   - True zero-copy RX & scatter-gather TX directly via mbuf_data_to_physical()
 *   - Hardware IPv4/TCP/UDP/IPv6 TX & RX checksum offload (TXCOEN + RXCOEN + RBOF=2)
 *   - Line-rate RP1 AXI pipelining (GEM_AMP = 0x00010808: ar2r=8, aw2w=8, aw2b_fill=1)
 *   - IEEE 802.3x PAUSE hardware flow control + 16-beat AXI bursts + full packet SRAM
 *   - BCM54213PE RGMII-ID PHY MDIO management (1000/100/10 Mbps Full/Half Duplex)
 *   - Interrupt-driven RX/TX (up to 128 chained mbufs per ifnet_input_extended call), XNU
 *     input polling under load, full BSD ifnet (en0), BPF (tcpdump) & SIOCGIFMEDIA support
 */

#include "eth_rp1_macb.hpp"
#include "gem.hpp"
#include "boot_device.hpp"
#include "rp1.hpp"
#include "rp1_msi.hpp"
#include "platform.hpp"
#include "power_plane.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"

namespace pectin::eth {

extern "C" void pectin_ethernet_publish_mac(const uint8_t mac[6]) noexcept;
extern "C" void pectin_ethernet_publish_link(bool up, uint32_t speed_mbps) noexcept;

namespace {

inline constexpr uint32_t kDefaultPhyAddr = 1u;  /* Pi 5: ethernet-phy@1; CM5 IO: ethernet-phy@0 */
uint32_t g_phy_addr                      = kDefaultPhyAddr;
inline constexpr uint32_t kRxRingSize    = 512u; /* 512 * 16B = 8 KiB (uncached ml_io_map ring) */
inline constexpr uint32_t kTxRingSize    = 512u; /* 512 * 16B = 8 KiB (uncached ml_io_map ring) */
inline constexpr uint32_t kRxBufSize     = 2048u;
inline constexpr uint32_t kRxBufOffset   = 2u;   /* 2-byte RBOF -> 4-byte aligned IP header */
inline constexpr uint32_t kRxBatchMax    = 128u;
inline constexpr uint32_t kTxMaxSegs     = 24u;

/* Cadence GEM register offsets */
inline constexpr uint32_t kRegNcr        = 0x0000u; /* Network Control */
inline constexpr uint32_t kRegNcfgr      = 0x0004u; /* Network Config */
inline constexpr uint32_t kRegNsr        = 0x0008u; /* Network Status */
inline constexpr uint32_t kRegUsrio      = 0x000Cu; /* User IO (RGMII) */
inline constexpr uint32_t kRegDmacfg     = 0x0010u; /* DMA Config */
inline constexpr uint32_t kRegTsr        = 0x0014u; /* Transmit Status */
inline constexpr uint32_t kRegRsr        = 0x0020u; /* Receive Status */
inline constexpr uint32_t kRegIsr        = 0x0024u; /* Interrupt Status */
inline constexpr uint32_t kRegIer        = 0x0028u; /* Interrupt Enable */
inline constexpr uint32_t kRegIdr        = 0x002Cu; /* Interrupt Disable */
inline constexpr uint32_t kRegImr        = 0x0030u; /* Interrupt Mask (1 = disabled) */
/* Queue 0 ISR bits: receive complete, RX/TX used bit read, transmit complete, RX overrun. */
inline constexpr uint32_t kIsrRcomp      = 1u << 1;
inline constexpr uint32_t kIsrRxubr      = 1u << 2;
inline constexpr uint32_t kIsrTxubr      = 1u << 3;
inline constexpr uint32_t kIsrTcomp      = 1u << 7;
inline constexpr uint32_t kIsrRovr       = 1u << 10;
inline constexpr uint32_t kRxIrqs        = kIsrRcomp | kIsrRxubr | kIsrRovr;
inline constexpr uint32_t kTxIrqs        = kIsrTcomp | kIsrTxubr;

inline constexpr uint32_t kRegAmp        = 0x0054u; /* AXI Max Pipeline */
inline constexpr uint32_t kRegHrb        = 0x0080u; /* Multicast Hash Bottom */
inline constexpr uint32_t kRegHrt        = 0x0084u; /* Multicast Hash Top */
inline constexpr uint32_t kRegSa1b       = 0x0088u; /* Specific Addr 1 Bottom */
inline constexpr uint32_t kRegSa1t       = 0x008Cu; /* Specific Addr 1 Top */
inline constexpr uint32_t kRegMid        = 0x00FCu; /* Module ID */
inline constexpr uint32_t kRegDcfg1      = 0x0280u; /* Design Config 1 */
inline constexpr uint32_t kRegDcfg6      = 0x0294u; /* Design Config 6 */

/* GEM statistics counters (clear-on-read; macb.h) */
inline constexpr uint32_t kRegStTxCnt    = 0x0108u; /* Frames transmitted OK */
inline constexpr uint32_t kRegStTxUrun   = 0x0134u; /* TX underruns */
inline constexpr uint32_t kRegStRxCnt    = 0x0158u; /* Frames received OK */
inline constexpr uint32_t kRegStRxFcs    = 0x0190u; /* RX FCS errors */
inline constexpr uint32_t kRegStRxSymb   = 0x0198u; /* RX symbol errors */
inline constexpr uint32_t kRegStRxResErr = 0x01A0u; /* RX resource errors (no free descriptor) */
inline constexpr uint32_t kRegStRxOvr    = 0x01A4u; /* RX overruns */

/* RP1 blocks inside BAR1 (rp1.dtsi, pinctrl-rp1.c and clk-rp1.c from raspberrypi/linux rpi-6.12.y) */
inline constexpr uint64_t kRp1ClocksOff  = 0x18000ULL; /* rp1_clocks @ 0xc0_40018000 */
inline constexpr uint64_t kRp1IoBank1    = 0xd4000ULL; /* io_bank0 + 0x4000: GPIO 28..33 */
inline constexpr uint64_t kRp1SysRio1    = 0xe4000ULL; /* sys_rio0 + 0x4000 */
inline constexpr uint64_t kRp1PadsBank1  = 0xf4000ULL; /* pads0 + 0x4000 (pin j at +0x4 + 4*j) */

/* bcm2712-rpi-5-b.dts: phy-reset-gpios = <&rp1_gpio 32 GPIO_ACTIVE_LOW>; phy-reset-duration = <5>; */
inline constexpr uint32_t kEthRstIdx     = 32u - 28u;
inline constexpr uint32_t kEthRstBit     = 1u << kEthRstIdx;
inline constexpr uint32_t kGpioStatusOff = kEthRstIdx * 8u;
inline constexpr uint32_t kGpioCtrlOff   = kEthRstIdx * 8u + 4u;
inline constexpr uint32_t kPadOff        = 0x04u + kEthRstIdx * 4u;
inline constexpr uint32_t kGpioFuncselMask = 0x1Fu;
inline constexpr uint32_t kGpioOutoverMask = 0x3000u; /* 0 = drive from peripheral (SYS_RIO) */
inline constexpr uint32_t kGpioOeoverMask  = 0xC000u; /* 0 = OE from peripheral (SYS_RIO) */
inline constexpr uint32_t kGpioFuncselRio  = 5u;
inline constexpr uint32_t kPadInEnable     = 1u << 6;
inline constexpr uint32_t kPadOutDisable   = 1u << 7;
inline constexpr uint32_t kRioOut          = 0x00u;
inline constexpr uint32_t kRioOe           = 0x04u;
inline constexpr uint32_t kRioIn           = 0x08u;
inline constexpr uint32_t kRioSetAlias     = 0x2000u;
inline constexpr uint32_t kRioClrAlias     = 0x3000u;

/* RP1 clock manager (clk-rp1.c) */
inline constexpr uint32_t kClkPllSysCs     = 0x08000u;
inline constexpr uint32_t kClkPllSysSec    = 0x08014u;
inline constexpr uint32_t kClkEthCtrl      = 0x00064u;
inline constexpr uint32_t kClkEthDivInt    = 0x00068u;
inline constexpr uint32_t kClkEthTsuCtrl   = 0x00134u;
inline constexpr uint32_t kClkEthTsuDivInt = 0x00138u;
inline constexpr uint32_t kClkCtrlEnable   = 1u << 11;
inline constexpr uint32_t kClkCtrlAuxMask  = 0x3E0u;   /* AUXSRC [9:5]; 0 = pll_sys_sec / xosc */
inline constexpr uint32_t kPllCsLock       = 1u << 31;
inline constexpr uint32_t kPllSecDivMask   = 0x1F00u;
inline constexpr uint32_t kPllSecRst       = 1u << 16;
inline constexpr uint32_t kPllSecImpl      = 1u << 31;

/* IEEE 802.3 Clause 22 + Broadcom BCM54xx PHY registers */
inline constexpr uint32_t kMiiPhyId1     = 0x02u;
inline constexpr uint32_t kMiiPhyId2     = 0x03u;

/* Log budgets so a flapping link or a stuck counter cannot flood the serial console */
inline constexpr uint32_t kLinkLogMax    = 32u;
inline constexpr uint32_t kStatsLogMax   = 60u;
/* Keep packet headers out of the system console, even during verbose boots. */
inline constexpr uint32_t kFrameLogMax   = 0u;
inline constexpr uint64_t kStatsPeriodUs = 5000000ULL;

/* NCR bits */
inline constexpr uint32_t kNcrRe         = (1u << 2);
inline constexpr uint32_t kNcrTe         = (1u << 3);
inline constexpr uint32_t kNcrMpe        = (1u << 4);
inline constexpr uint32_t kNcrClrstat    = (1u << 5);
inline constexpr uint32_t kNcrThalt      = (1u << 10);
inline constexpr uint32_t kTsrTgo        = (1u << 3);  /* a frame is being transmitted */


/* Darwin BSD networking constants (verified against xnu-11215.1.10) */
inline constexpr uint32_t kIftEther          = 6u;
inline constexpr uint32_t kIfnetFamilyEther  = 2u;
inline constexpr uint32_t kDltEn10mb         = 1u;
inline constexpr uint8_t  kAfLink            = 18u;
inline constexpr uint16_t kIffBroadcast      = 0x0002u;
inline constexpr uint16_t kIffRunning        = 0x0040u;
inline constexpr uint16_t kIffSimplex        = 0x0800u;
inline constexpr uint16_t kIffMulticast      = 0x8000u;
inline constexpr uint32_t kMbufDontWait      = 1u;
inline constexpr uint32_t kIfnetCsumIp       = 0x00000001u;
inline constexpr uint32_t kIfnetCsumTcp      = 0x00000002u;
inline constexpr uint32_t kIfnetCsumUdp      = 0x00000004u;
inline constexpr uint32_t kIfnetCsumTcp6     = 0x00000020u;
inline constexpr uint32_t kIfnetCsumUdp6     = 0x00000040u;
inline constexpr uint32_t kIfnetVlanMtu      = 0x00020000u;
inline constexpr uint32_t kIfnetRxCsum       = 0x20000000u;

using RxRing = gem::Ring<kRxRingSize>;
using TxRing = gem::Ring<kTxRingSize>;

/* Heap-allocated driver state to keep static .bss tiny */
struct DriverState {
    MmioRegion mmio;
    IOLock *tx_lock;
    IOLock *mdio_lock;
    ifnet_t ifp;

    /* 64-bit physically contiguous descriptor rings (each 512 * 16B = 8 KiB) */
    IOBufferMemoryDescriptor *owners[gem::page_count];
    uint64_t physical[gem::page_count];

    gem::Descriptor *rx_ring;
    gem::Descriptor *tx_ring;
    gem::Descriptor *dummy_desc;
    uint8_t *tx_lin_va;

    bool tx_lin_busy;      /* tx_lin holds a frame the GEM has not finished sending */
    mbuf_t tx_held;        /* dequeued frame the ring had no room for; the start thread owns it */
    bool tx_stalled;       /* the start callback stopped on a full ring (tx_lock) */
    bool tx_kick_pending;  /* TSTART was written while TGO was set and may be lost (tx_lock) */
    IOSimpleLock *irq_lock;
    IOLock *rx_lock;       /* one reader of the receive ring at a time */
    bool rx_polled;        /* XNU polls the receive ring and its interrupts stay off (rx_lock) */
    bool irq_pending;      /* the GEM interrupted since the worker last armed it (irq_lock) */
    uint64_t irqs;
    uint64_t dma_hi_mask;  /* 0x10_0000_0000ULL (64 GiB hole-free RC_BAR4) */
    uint64_t rp1_bar1_pa;  /* Live RP1 BAR1 CPU physical base (0x1c_0000_0000 or 0x1f_0000_0000) */

    mbuf_t rx_mbufs[kRxRingSize];
    gem::TxMeta tx_meta[kTxRingSize];
    uint32_t rx_tail;
    uint32_t tx_head;
    uint32_t tx_tail;

    uint8_t mac[6];
    uint32_t mtu;
    uint32_t speed_mbps;
    bool full_duplex;
    bool link_up;
    bool promisc;
    bool running;
    bool online;

    uint64_t rx_packets;
    uint64_t tx_packets;
    uint64_t rx_drops;
    uint64_t tx_drops;

    /* PHY / diagnostics state */
    bool phy_ok;            /* PHY answers on MDIO (ID/BMSR not all-ones) */
    bool phy_ok_known;
    uint32_t link_logs;
    uint32_t stats_logs;
    uint32_t rx_frame_logs;
    uint32_t tx_frame_logs;     /* racy across output threads; only bounds a log budget */
    uint64_t last_stats_us;
    uint64_t hw_tx_ok;
    uint64_t hw_rx_ok;
    uint64_t hw_rx_fcs;
    uint64_t hw_rx_symb;
    uint64_t hw_rx_reserr;
    uint64_t hw_rx_ovr;
    uint64_t hw_tx_urun;
    uint64_t logged_sum;    /* sum of all counters at the last stats line */
};

DriverState *g_drv = nullptr;
/* Selected once on the serialized bring-up path, before publishing en0. */
uint8_t g_boot_mac[6]{};
bool g_boot_mac_valid = false;

bool cache_boot_mac(const uint8_t mac[6], const char *source) noexcept {
    if ((mac[0] & 1u) != 0u || (mac[0] | mac[1] | mac[2] | mac[3] | mac[4] | mac[5]) == 0u)
        return false;
    mem_copy(g_boot_mac, mac, sizeof(g_boot_mac));
    g_boot_mac_valid = true;
    klog("[pectin:ethernet] MAC source=%s %02x:%02x:%02x:%02x:%02x:%02x\n", source,
         mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]);
    return true;
}

bool cache_gem_mac(const MmioRegion &gem) noexcept {
    const uint32_t bottom = gem.rd32(kRegSa1b);
    const uint32_t top = gem.rd32(kRegSa1t);
    if (top == 0xFFFFFFFFu) return false;
    const uint8_t mac[6] = {
        static_cast<uint8_t>(bottom), static_cast<uint8_t>(bottom >> 8),
        static_cast<uint8_t>(bottom >> 16), static_cast<uint8_t>(bottom >> 24),
        static_cast<uint8_t>(top), static_cast<uint8_t>(top >> 8),
    };
    return cache_boot_mac(mac, "RP1 GEM SA1");
}

inline uint64_t to_rp1_dma(uint64_t host_pa) noexcept {
    return host_pa | g_drv->dma_hi_mask;
}

/* =========================================================================
 * BCM54213PE MDIO PHY Access (Clause 22 via MACB_MAN)
 * ========================================================================= */
struct PhyPort {
    DriverState &driver;
    void lock() const { kpi_IOLockLock(driver.mdio_lock); }
    void unlock() const { kpi_IOLockUnlock(driver.mdio_lock); }
    uint32_t read(uint32_t offset) const { return driver.mmio.rd32(offset); }
    void write(uint32_t offset, uint32_t value) const { driver.mmio.wr32(offset, value); }
    void delay(uint32_t us) const { udelay(us); }
};

int mdio_read(uint32_t phy, uint32_t reg) noexcept {
    PhyPort port{*g_drv};
    return gem::access(gem::mdio(port), gem::Operation::read, phy, reg);
}

void write_mac_hw(const uint8_t mac[6]) noexcept {
    const uint32_t bot = static_cast<uint32_t>(mac[0]) |
                         (static_cast<uint32_t>(mac[1]) << 8) |
                         (static_cast<uint32_t>(mac[2]) << 16) |
                         (static_cast<uint32_t>(mac[3]) << 24);
    const uint32_t top = static_cast<uint32_t>(mac[4]) |
                         (static_cast<uint32_t>(mac[5]) << 8);
    g_drv->mmio.wr32(kRegSa1b, bot);
    g_drv->mmio.wr32(kRegSa1t, top);
}

void apply_mac_link_config(uint32_t speed_mbps, bool fdx, bool promisc) noexcept {
    g_drv->mmio.wr32(kRegNcfgr, gem::configuration({speed_mbps, fdx}, promisc));
}

/* An MDIO read with nobody driving MDIO (PHY absent / held in reset) returns 0xFFFF. */

/* XNU kern_event_msg + net_event_data for KEV_DL_LINK_ON / KEV_DL_LINK_OFF, as IONetworkInterface
 * posts them. IPConfiguration (DHCP) waits for these when an interface starts with link down. */
struct KevDlLinkMsg {
    uint32_t total_size;
    uint32_t vendor_code;  /* KEV_VENDOR_APPLE */
    uint32_t kev_class;    /* KEV_NETWORK_CLASS */
    uint32_t kev_subclass; /* KEV_DL_SUBCLASS */
    uint32_t id;
    uint32_t event_code;   /* KEV_DL_LINK_OFF = 12, KEV_DL_LINK_ON = 13 */
    uint32_t if_family;
    uint32_t if_unit;
    char if_name[16];
};
static_assert(sizeof(KevDlLinkMsg) == 48u, "kern_event_msg header (24) + net_event_data (24)");

void post_link_event(bool up) noexcept {
    if (!g_drv->ifp || !g_drv->online) return;
    KevDlLinkMsg ev{};
    ev.total_size = sizeof(ev);
    ev.vendor_code = 1u;
    ev.kev_class = 1u;
    ev.kev_subclass = 2u;
    ev.event_code = up ? 13u : 12u;
    ev.if_family = kIfnetFamilyEther;
    ev.if_unit = 0u;
    ev.if_name[0] = 'e';
    ev.if_name[1] = 'n';
    const errno_t err = kpi_ifnet_event(g_drv->ifp, &ev);
    if (err != 0 && g_drv->link_logs < kLinkLogMax) {
        g_drv->link_logs++;
        klog("[pectin:ethernet] ifnet_event(LINK_%s) failed: err=%d\n", up ? "ON" : "OFF", err);
    }
}

void poll_phy_link(bool worker) noexcept {
    PhyPort port{*g_drv};
    const gem::Link link{
        gem::mdio(port),
        [](void *ctx, bool responding, uint16_t bmsr) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            d.phy_ok_known = true;
            d.phy_ok = responding;
            if (!responding && d.link_logs < kLinkLogMax) {
                ++d.link_logs;
                klog("[pectin:ethernet] PHY@%u not answering on MDIO (BMSR=0x%04x) -> link DOWN\n",
                     g_phy_addr, bmsr);
            }
        },
        [](void *ctx, gem::Mode mode, bool up) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            d.link_up = up;
            d.speed_mbps = mode.mbps;
            d.full_duplex = mode.full;
        },
        [](void *ctx) noexcept { return static_cast<PhyPort *>(ctx)->driver.promisc; },
        [](void *ctx, uint32_t config, uint64_t baud) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            d.mmio.wr32(kRegNcfgr, config);
            if (d.ifp) kpi_ifnet_set_baudrate(d.ifp, baud);
        },
        [](void *ctx) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            if (d.link_logs >= kLinkLogMax) return false;
            ++d.link_logs;
            return true;
        },
        [](void *ctx, uint16_t bmsr, uint16_t aux, uint16_t lpa, uint16_t st1000) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            klog("[pectin:ethernet] Link %s: %u Mbps %s-duplex (PHY BMSR=0x%04x AUX=0x%04x LPA=0x%04x "
                 "STAT1000=0x%04x NCFGR=0x%08x NSR=0x%08x)\n",
                 d.link_up ? "UP" : "DOWN", d.speed_mbps, d.full_duplex ? "full" : "half", bmsr, aux,
                 lpa, st1000, d.mmio.rd32(kRegNcfgr), d.mmio.rd32(kRegNsr));
        },
        post_link_event,
        [](void *ctx, uint16_t bmsr, bool done) noexcept {
            auto &d = static_cast<PhyPort *>(ctx)->driver;
            klog("[pectin:ethernet] async autoneg started: BMSR=0x%04x an_done=%u link=%s %u Mbps %s\n",
                 bmsr, unsigned(done), d.link_up ? "UP" : "NEGOTIATING", d.speed_mbps, d.full_duplex ? "FD" : "HD");
        },
    };
    const auto &d = *g_drv;
    const gem::LinkState previous{{d.speed_mbps, d.full_duplex}, d.phy_ok_known, d.phy_ok, d.link_up};
    gem::pectin_ethernet_poll(&link, g_phy_addr, previous, worker);
}

/* =========================================================================
 * RP1 Ethernet clocks, BCM54213PE hardware reset (RP1 GPIO32) and PHY setup
 * ========================================================================= */

/* Linux macb_clk_init() enables tx_clk (RP1 clk_eth, 125 MHz from pll_sys_sec) and tsu_clk
 * (clk_eth_tsu, 50 MHz from xosc). The RGMII TXC at 1000 Mbps is clk_eth; without it nothing
 * leaves the MAC. Only fill in what is off; never retune a clock that is already running. */
void rp1_eth_clocks_setup() noexcept {
    MmioRegion clk{};
    if (!clk.map(g_drv->rp1_bar1_pa + kRp1ClocksOff, 0x9000u)) {
        klog("[pectin:ethernet] RP1 clocks map failed -> clk_eth untouched\n");
        return;
    }
    const uint32_t pll_cs = clk.rd32(kClkPllSysCs);
    const uint32_t sec0 = clk.rd32(kClkPllSysSec);
    const uint32_t eth0 = clk.rd32(kClkEthCtrl);
    const uint32_t ediv0 = clk.rd32(kClkEthDivInt);
    const uint32_t tsu0 = clk.rd32(kClkEthTsuCtrl);
    const uint32_t tdiv0 = clk.rd32(kClkEthTsuDivInt);
    klog("[pectin:ethernet] RP1 clocks before: PLL_SYS_CS=0x%08x PLL_SYS_SEC=0x%08x CLK_ETH ctrl=0x%08x div=%u "
         "CLK_ETH_TSU ctrl=0x%08x div=%u\n", pll_cs, sec0, eth0, ediv0, tsu0, tdiv0);
    if (pll_cs == 0xFFFFFFFFu && eth0 == 0xFFFFFFFFu) return;

    if ((eth0 & kClkCtrlEnable) == 0u) {
        if ((pll_cs & kPllCsLock) != 0u && (sec0 & kPllSecImpl) != 0u && (sec0 & kPllSecRst) != 0u) {
            /* pll_sys_sec off: 1 GHz pll_sys_core / 8 = 125 MHz (rp1.dtsi assigned rate) */
            uint32_t sec = (sec0 & ~kPllSecDivMask) | (8u << 8) | kPllSecRst;
            clk.wr32(kClkPllSysSec, sec);
            udelay(1u);
            clk.wr32(kClkPllSysSec, sec & ~kPllSecRst);
        }
        clk.wr32(kClkEthDivInt, 1u);
        clk.wr32(kClkEthCtrl, (eth0 & ~kClkCtrlAuxMask) | kClkCtrlEnable); /* AUXSRC 0 = pll_sys_sec */
    }
    if ((tsu0 & kClkCtrlEnable) == 0u) {
        clk.wr32(kClkEthTsuDivInt, 1u);
        clk.wr32(kClkEthTsuCtrl, (tsu0 & ~kClkCtrlAuxMask) | kClkCtrlEnable); /* AUXSRC 0 = xosc */
    }
    const uint32_t sec1 = clk.rd32(kClkPllSysSec);
    klog("[pectin:ethernet] RP1 clocks after: PLL_SYS_SEC=0x%08x (div=%u rst=%u) CLK_ETH ctrl=0x%08x div=%u "
         "CLK_ETH_TSU ctrl=0x%08x div=%u\n", sec1, (sec1 & kPllSecDivMask) >> 8, (sec1 & kPllSecRst) ? 1u : 0u,
         clk.rd32(kClkEthCtrl), clk.rd32(kClkEthDivInt), clk.rd32(kClkEthTsuCtrl), clk.rd32(kClkEthTsuDivInt));
}

/* Same sequence as Linux macb_mdio_reset(): drive ETH_RST_N (RP1 GPIO32, active low) low for
 * phy-reset-duration (5 ms), then high. Nothing else on the Pectin boot path releases this pin,
 * and a PHY held in reset leaves MDIO floating high: every PHY register reads 0xFFFF. */
bool phy_hw_reset() noexcept {
    MmioRegion io{}, rio{}, pads{};
    const uint64_t rp1 = g_drv->rp1_bar1_pa;
    if (!io.map(rp1 + kRp1IoBank1, 0x100u) || !rio.map(rp1 + kRp1SysRio1, 0x4000u) ||
        !pads.map(rp1 + kRp1PadsBank1, 0x100u)) {
        klog("[pectin:ethernet] RP1 GPIO32 map failed -> PHY reset untouched\n");
        return false;
    }
    const uint32_t st0 = io.rd32(kGpioStatusOff);
    const uint32_t ctrl0 = io.rd32(kGpioCtrlOff);
    const uint32_t pad0 = pads.rd32(kPadOff);
    const uint32_t out0 = rio.rd32(kRioOut);
    const uint32_t oe0 = rio.rd32(kRioOe);
    const uint32_t in0 = rio.rd32(kRioIn);
    klog("[pectin:ethernet] ETH_RST_N GPIO32 before: status=0x%08x ctrl=0x%08x pad=0x%02x out=%u oe=%u in=%u\n",
         st0, ctrl0, pad0, (out0 & kEthRstBit) ? 1u : 0u, (oe0 & kEthRstBit) ? 1u : 0u,
         (in0 & kEthRstBit) ? 1u : 0u);
    if (ctrl0 == 0xFFFFFFFFu && pad0 == 0xFFFFFFFFu) {
        klog("[pectin:ethernet] RP1 GPIO not responding -> PHY reset untouched\n");
        return false;
    }

    /* Assert reset: level low, then output enable, pad output on + input on, then hand to SYS_RIO */
    rio.wr32(kRioClrAlias + kRioOut, kEthRstBit);
    rio.wr32(kRioSetAlias + kRioOe, kEthRstBit);
    pads.wr32(kPadOff, (pad0 & ~kPadOutDisable) | kPadInEnable);
    io.wr32(kGpioCtrlOff, (ctrl0 & ~(kGpioFuncselMask | kGpioOutoverMask | kGpioOeoverMask)) | kGpioFuncselRio);
    udelay(10000u); /* >= phy-reset-duration (5 ms) */

    /* Release reset */
    rio.wr32(kRioSetAlias + kRioOut, kEthRstBit);
    udelay(20000u);
    klog("[pectin:ethernet] ETH_RST_N GPIO32 after: ctrl=0x%08x pad=0x%02x out=%u oe=%u in=%u (PHY reset released)\n",
         io.rd32(kGpioCtrlOff), pads.rd32(kPadOff), (rio.rd32(kRioOut) & kEthRstBit) ? 1u : 0u,
         (rio.rd32(kRioOe) & kEthRstBit) ? 1u : 0u, (rio.rd32(kRioIn) & kEthRstBit) ? 1u : 0u);
    return true;
}

void phy_configure() noexcept {
    PhyPort port{*g_drv};
    const auto bus = gem::mdio(port);
    const auto setup = gem::pectin_ethernet_configure(&bus, g_phy_addr);
    klog("[pectin:ethernet] PHY setup: BMCR 0x%04x->0x%04x ADV=0x%04x CTRL1000=0x%04x AUXMISC=0x%04x "
         "CLKCTL=0x%04x (rgmii-id: rxskew=%u gtxdly=%u) autoneg restarted\n",
         setup.previous, setup.restarted, setup.advertised, setup.ctrl1000, setup.misc, setup.clock,
         unsigned(setup.rx_skew), unsigned(setup.tx_delay));
}

/* Short frame summary for the first few RX/TX frames: shows ARP / DHCP actually moving. */
void log_frame(const char *dir, uint32_t n, const uint8_t *f, uint32_t len, uint32_t wire_len) noexcept {
    if (len < 14u) return;
    const uint32_t et = (static_cast<uint32_t>(f[12]) << 8) | f[13];
    uint32_t proto = 0u, sport = 0u, dport = 0u, arp_op = 0u;
    if (et == 0x0800u && len >= 14u + 20u + 4u) {
        const uint32_t ihl = (f[14] & 0x0Fu) * 4u;
        proto = f[23];
        if ((proto == 17u || proto == 6u) && len >= 14u + ihl + 4u) {
            sport = (static_cast<uint32_t>(f[14 + ihl]) << 8) | f[15 + ihl];
            dport = (static_cast<uint32_t>(f[16 + ihl]) << 8) | f[17 + ihl];
        }
    } else if (et == 0x0806u && len >= 14u + 8u) {
        arp_op = (static_cast<uint32_t>(f[20]) << 8) | f[21];
    }
    klog("[pectin:ethernet] %s#%u len=%u dst=%02x:%02x:%02x:%02x:%02x:%02x src=%02x:%02x:%02x:%02x:%02x:%02x "
         "type=0x%04x ipproto=%u ports=%u->%u arp_op=%u\n",
         dir, n, wire_len, f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11],
         et, proto, sport, dport, arp_op);
}

/* Rate-limited (every 5 s, only when something moved, at most kStatsLogMax lines) counters.
 * hw_* are the GEM's own MAC counters: they move even when DMA or the stack is broken. */
void log_stats_if_due(uint64_t now) noexcept {
    if (now - g_drv->last_stats_us < kStatsPeriodUs) return;
    g_drv->last_stats_us = now;
    g_drv->hw_tx_ok += g_drv->mmio.rd32(kRegStTxCnt);
    g_drv->hw_tx_urun += g_drv->mmio.rd32(kRegStTxUrun);
    g_drv->hw_rx_ok += g_drv->mmio.rd32(kRegStRxCnt);
    g_drv->hw_rx_fcs += g_drv->mmio.rd32(kRegStRxFcs);
    g_drv->hw_rx_symb += g_drv->mmio.rd32(kRegStRxSymb);
    g_drv->hw_rx_reserr += g_drv->mmio.rd32(kRegStRxResErr);
    g_drv->hw_rx_ovr += g_drv->mmio.rd32(kRegStRxOvr);
    const uint64_t sum = g_drv->rx_packets + g_drv->tx_packets + g_drv->rx_drops + g_drv->tx_drops +
                         g_drv->hw_tx_ok + g_drv->hw_tx_urun + g_drv->hw_rx_ok + g_drv->hw_rx_fcs +
                         g_drv->hw_rx_symb + g_drv->hw_rx_reserr + g_drv->hw_rx_ovr;
    /* Always print the first line (proves the thread runs, even with zero traffic) */
    if (g_drv->stats_logs != 0u && sum == g_drv->logged_sum) return;
    if (g_drv->stats_logs >= kStatsLogMax) return;
    g_drv->logged_sum = sum;
    g_drv->stats_logs++;
    klog("[pectin:ethernet] stats link=%s: sw rx=%llu tx=%llu rxdrop=%llu txdrop=%llu | gem txok=%llu rxok=%llu "
         "fcs=%llu sym=%llu reserr=%llu ovr=%llu urun=%llu | NSR=0x%x TSR=0x%x RSR=0x%x%s\n",
         g_drv->link_up ? "UP" : "DOWN",
         static_cast<unsigned long long>(g_drv->rx_packets), static_cast<unsigned long long>(g_drv->tx_packets),
         static_cast<unsigned long long>(g_drv->rx_drops), static_cast<unsigned long long>(g_drv->tx_drops),
         static_cast<unsigned long long>(g_drv->hw_tx_ok), static_cast<unsigned long long>(g_drv->hw_rx_ok),
         static_cast<unsigned long long>(g_drv->hw_rx_fcs), static_cast<unsigned long long>(g_drv->hw_rx_symb),
         static_cast<unsigned long long>(g_drv->hw_rx_reserr), static_cast<unsigned long long>(g_drv->hw_rx_ovr),
         static_cast<unsigned long long>(g_drv->hw_tx_urun),
         g_drv->mmio.rd32(kRegNsr), g_drv->mmio.rd32(kRegTsr), g_drv->mmio.rd32(kRegRsr),
         (g_drv->stats_logs == kStatsLogMax) ? " (stats log budget used up)" : "");
}

/* =========================================================================
 * RX & TX Ring Allocation, Arming, Zero-Copy Reclaim and Delivery
 * ========================================================================= */
mbuf_t alloc_rx_mbuf(uint64_t *out_pa) noexcept {
    mbuf_t m = nullptr;
    unsigned int one_chunk = 1u;
    if (kpi_mbuf_allocpacket(kMbufDontWait, kRxBufSize, &one_chunk, &m) != 0 || !m) {
        return nullptr;
    }
    void *data = kpi_mbuf_data(m);
    if (!data) {
        kpi_mbuf_freem(m);
        return nullptr;
    }
    const uint64_t pa = kpi_mbuf_data_to_physical(data);
    if (!pa) {
        kpi_mbuf_freem(m);
        return nullptr;
    }
    /* Invalidate cache BEFORE giving buffer to non-coherent RP1 DMA */
    cpu_cache_clean_inv(data, kRxBufSize);
    *out_pa = to_rp1_dma(pa);
    return m;
}

struct RingStartup {
    DriverState &driver;

    void park(uint32_t rx, uint32_t tx) const {
        driver.dummy_desc[0].low = rx;
        driver.dummy_desc[0].status = 0;
        driver.dummy_desc[1].low = 0;
        driver.dummy_desc[1].status = tx;
    }

    void reset_tx(unsigned slot, uint32_t status) const {
        auto &entry = driver.tx_ring[slot];
        entry.low = 0;
        entry.high = 0;
        entry.reserved = 0;
        entry.status = status;
        driver.tx_meta[slot] = {};
    }

    void finish_tx() const {
        driver.tx_lin_busy = false;
        platform::dsb_sy();
    }

    uint64_t allocate_rx(unsigned slot) const {
        uint64_t address = 0;
        mbuf_t packet = alloc_rx_mbuf(&address);
        if (!packet) {
            klog("[pectin:ethernet] failed to allocate RX mbuf #%u\n", slot);
            return 0;
        }
        driver.rx_mbufs[slot] = packet;
        return address;
    }
};

struct QueueRegisters {
    MmioRegion &regs;

    void configure(uint32_t pipeline, uint32_t dma) const {
        regs.wr32(kRegAmp, pipeline);
        regs.wr32(kRegDmacfg, dma);
    }

    void wr32(uint32_t offset, uint32_t data) const { regs.wr32(offset, data); }
};

// Descriptor rings and the parked page are write-combined, the only CPU mapping
// of each, as Apple allocates uncached DMA memory. The linear copy stays cached.
struct RingMemory {
    IOBufferMemoryDescriptor *allocate(bool uncached) const {
        constexpr IOOptionBits write_combine = 0x400;  // kIOMapWriteCombineCache
        return kpi_IOBufferMemoryDescriptor_withOptions(kIODirectionInOut | (uncached ? write_combine : 0),
                                                        kHostPageSize, kHostPageSize);
    }

    void *prepare(IOBufferMemoryDescriptor *buffer, uint64_t &physical, bool uncached) const {
        auto *md = reinterpret_cast<IOMemoryDescriptor *>(buffer);
        if (kpi_IOGeneralMemoryDescriptor_prepare(md, kIODirectionInOut) != kIOReturnSuccess) return nullptr;
        IOByteCount bytes = 0;
        const auto address = kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(md, 0, &bytes, 0);
        if (!address || bytes < kHostPageSize) return nullptr;
        physical = address;
        auto *cpu = kpi_IOBufferMemoryDescriptor_getBytesNoCopy(buffer);
        if (cpu && uncached) mem_zero(cpu, kHostPageSize);
        return cpu;
    }
};

bool init_rings() noexcept {
    static_assert(kRxRingSize * sizeof(gem::Descriptor) <= kHostPageSize);
    static_assert(kTxRingSize * sizeof(gem::Descriptor) <= kHostPageSize);
    RingMemory memory;
    void *mapped[gem::page_count]{};
    if (!gem::allocate(memory, g_drv->owners, mapped, g_drv->physical)) return false;
    g_drv->rx_ring = static_cast<gem::Descriptor *>(mapped[gem::receive]);
    g_drv->tx_ring = static_cast<gem::Descriptor *>(mapped[gem::transmit]);
    g_drv->dummy_desc = static_cast<gem::Descriptor *>(mapped[gem::parked]);
    g_drv->tx_lin_va = static_cast<uint8_t *>(mapped[gem::linear]);

    RingStartup rings{*g_drv};
    if (!gem::initialize(rings, {g_drv->rx_ring, platform::dsb_st}, RxRing::mask, TxRing::mask)) return false;
    g_drv->rx_tail = 0u;
    g_drv->tx_head = 0u;
    g_drv->tx_tail = 0u;
    return true;
}

void recover_tx_locked(DriverState &d, unsigned completed) noexcept {
    const gem::Recovery recovery{
        &d,
        [](void *ctx) noexcept {
            auto &driver = *static_cast<DriverState *>(ctx);
            if (!driver.ifp) return;
            driver.tx_stalled = false;
            kpi_ifnet_start(driver.ifp);
        },
        [](void *ctx) noexcept { return static_cast<DriverState *>(ctx)->tx_kick_pending; },
        [](void *ctx) noexcept {
            auto &driver = *static_cast<DriverState *>(ctx);
            driver.tx_kick_pending = false;
            const auto base = uint32_t(to_rp1_dma(driver.physical[gem::transmit]));
            return gem::Position{driver.tx_head, driver.tx_tail, TxRing::mask, base};
        },
        gem::tx_control(d.mmio),
    };
    gem::pectin_ethernet_recover(&recovery, completed, d.tx_stalled);
}

/* Reclaim all hardware-completed TX descriptors (caller MUST hold tx_lock). Room in the ring
 * restarts a start callback that stopped on a full ring. */
uint32_t reclaim_tx_locked(const gem::TxControl *ack = nullptr) noexcept {
    const gem::Consumer consumer{
        {g_drv->tx_ring, platform::dsb_st}, g_drv->tx_meta,
        [](void *m) noexcept { kpi_mbuf_freem(static_cast<mbuf_t>(m)); },
        ack, platform::dsb_ld,
    };
    const unsigned total = gem::pectin_ethernet_reclaim(&consumer, &g_drv->tx_tail, g_drv->tx_head,
                                                        TxRing::mask, &g_drv->tx_lin_busy);
    // Return the exclusive tail and busy flag before waking the interface.
    recover_tx_locked(*g_drv, total);
    return total;
}

struct InputBatch {
    DriverState &driver;
    mbuf_t first = nullptr, last = nullptr;
    ifnet_stat_increment_param stats{};

    void acquire() const { platform::dsb_ld(); }

    mbuf_t detached = nullptr;
    gem::Delivery delivery{};

    uint64_t reuse(unsigned slot, bool dropped) {
        if (dropped) ++driver.rx_drops;
        void *bytes = kpi_mbuf_data(driver.rx_mbufs[slot]);
        cpu_cache_clean_inv(bytes, kRxBufSize);
        return to_rp1_dma(kpi_mbuf_data_to_physical(bytes));
    }

    uint64_t replace(unsigned slot, gem::Delivery frame) {
        uint64_t address = 0;
        mbuf_t replacement = alloc_rx_mbuf(&address);
        if (!replacement) return 0;
        detached = driver.rx_mbufs[slot];
        driver.rx_mbufs[slot] = replacement;
        delivery = frame;
        return address;
    }

    // Rust has handed the replacement buffer to GEM before this call.
    void append() {
        mbuf_t packet = detached;
        const auto [length, payload, checked] = delivery;

        auto *base = static_cast<uint8_t *>(kpi_mbuf_data(packet));
        cpu_cache_clean_inv(base, length + kRxBufOffset);
        auto *header = base + kRxBufOffset;
        if (driver.rx_frame_logs < kFrameLogMax)
            log_frame("RX", ++driver.rx_frame_logs, header, length, length);
        kpi_mbuf_pkthdr_setheader(packet, header);
        kpi_mbuf_setdata(packet, header + gem::header_bytes, payload);
        kpi_mbuf_pkthdr_setlen(packet, payload);
        kpi_mbuf_pkthdr_setrcvif(packet, driver.ifp);
        kpi_mbuf_setnextpkt(packet, nullptr);
        if (checked.flags) kpi_mbuf_set_csum_performed(packet, checked.flags, checked.sum);
        kpi_bpf_tap_in(driver.ifp, kDltEn10mb, packet, header, gem::header_bytes);

        if (last) kpi_mbuf_setnextpkt(last, packet);
        else first = packet;
        last = packet;
        ++driver.rx_packets;
    }

    void finish(gem::Batch batch) {
        stats.packets_in = batch.packets;
        stats.bytes_in = batch.bytes;
        stats.errors_in = batch.errors;
        stats.dropped = batch.dropped;
    }

    void check_status() {
        const auto status = driver.mmio.rd32(kRegRsr);
        if (status & 15) driver.mmio.wr32(kRegRsr, status & 15);
        if (status & 8)
            klog("[pectin:ethernet] RX HRESP error! RSR=0x%08x RBQP=0x%08x tail=%u\n",
                 status, driver.mmio.rd32(gem::rx_base), driver.rx_tail);
    }

    void submit() {
        check_status();
        if (first) kpi_ifnet_input_extended(driver.ifp, first, last, &stats);
    }
};

uint32_t poll_rx_batch() noexcept {
    if (!g_drv->running || !g_drv->ifp) return 0;
    platform::ScopedIoLock guard(g_drv->rx_lock);
    if (g_drv->rx_polled) return 0;
    InputBatch batch{*g_drv};
    auto count = gem::drain_batch({g_drv->rx_ring, platform::dsb_st}, g_drv->rx_tail, RxRing::mask, kRxBatchMax,
                                  kRxBufSize - kRxBufOffset, batch);
    batch.submit();
    return count;
}

// XNU's poller, once input polling is on: hand back up to max_count frames.
void macb_input_poll(ifnet_t, uint32_t, uint32_t max_count, mbuf_t *first, mbuf_t *last,
                     uint32_t *count, uint32_t *bytes) noexcept {
    InputBatch batch{*g_drv};
    if (g_drv->running && max_count) {
        platform::ScopedIoLock guard(g_drv->rx_lock);
        gem::drain_batch({g_drv->rx_ring, platform::dsb_st}, g_drv->rx_tail, RxRing::mask, max_count,
                         kRxBufSize - kRxBufOffset, batch);
        batch.check_status();
    }
    if (first) *first = batch.first;
    if (last) *last = batch.last;
    if (count) *count = batch.stats.packets_in;
    if (bytes) *bytes = batch.stats.bytes_in;
}

void wake_worker(DriverState &d) noexcept;

// XNU switches between interrupts and polling by the rate of receive wakeups, as for
// IONetworkController::setInputPacketPollingEnable. Polling keeps receive interrupts off.
errno_t macb_input_ctl(ifnet_t, uint32_t command, uint32_t length, void *argument) noexcept {
    auto &d = *g_drv;
    auto *params = static_cast<ifnet_model_params *>(argument);
    if (length != sizeof(ifnet_model_params) || !params) return 22;   // EINVAL
    if (command == kIfnetCtlGetInputModel) {
        params->model = __atomic_load_n(&d.rx_polled, __ATOMIC_ACQUIRE) ? kIfnetModelInputPollOn
                                                                         : kIfnetModelInputPollOff;
        return 0;
    }
    if (command != kIfnetCtlSetInputModel || params->model > kIfnetModelInputPollOn) return 22;
    {
        platform::ScopedIoLock guard(d.rx_lock);
        __atomic_store_n(&d.rx_polled, params->model == kIfnetModelInputPollOn, __ATOMIC_RELEASE);
    }
    if (params->model == kIfnetModelInputPollOff) wake_worker(d);   // take the ring back
    return 0;
}

struct OutputMapping {
    mbuf_t next(mbuf_t m) const { return kpi_mbuf_next(m); }
    size_t length(mbuf_t m) const { return kpi_mbuf_len(m); }
    uint64_t map(mbuf_t m, size_t bytes) const {
        void *data = kpi_mbuf_data(m);
        const auto physical = data ? kpi_mbuf_data_to_physical(data) : 0;
        if (!physical) return 0;
        cpu_cache_clean_inv(data, bytes);
        return to_rp1_dma(physical);
    }
    DriverState &driver;
    mbuf_t packet;
    unsigned bytes;
    uint64_t copy(mbuf_t packet, unsigned length) const {
        kpi_mbuf_copydata(packet, 0, length, driver.tx_lin_va);
        cpu_cache_clean_inv(driver.tx_lin_va, length);
        return to_rp1_dma(driver.physical[gem::linear]);
    }
    void stall() const { driver.tx_stalled = true; }
    void commit(unsigned count, bool linear, unsigned next) const {
        platform::dsb_st();
        driver.tx_meta[driver.tx_head] = {packet, uint16_t(count), uint16_t(bytes), linear};
        if (linear) driver.tx_lin_busy = true;
        driver.tx_head = next;
    }
    void mark_pending() const { driver.tx_kick_pending = true; }
    void sent() const { ++driver.tx_packets; }
};

using Queued = gem::Queued;

Queued queue_frame(DriverState &d, mbuf_t packet, unsigned length) noexcept {
    platform::ScopedIoLock guard(d.tx_lock);
    if (!d.running) return Queued::dropped;
    const auto regs = gem::tx_control(d.mmio);
    reclaim_tx_locked(&regs);
    OutputMapping mapping{d, packet, length};
    gem::Fragment parts[kTxMaxSegs];
    return gem::submit(mapping, regs, {d.tx_ring, platform::dsb_st}, packet, length, parts,
                       d.tx_head, d.tx_tail, TxRing::mask, d.tx_lin_busy).result;
}

// XNU's start callback runs on the interface's own thread, one call at a
// time. Dequeue while the ring has room; a frame that does not fit waits
// in tx_held until transmit completion calls ifnet_start again.
void macb_start(ifnet_t ifp) noexcept {
    if (!g_drv) return;
    auto &d = *g_drv;
    for (;;) {
        mbuf_t m = d.tx_held;
        d.tx_held = nullptr;
        const bool fresh = !m;
        if (fresh && kpi_ifnet_dequeue(ifp, &m)) return;
        if (!m) return;

        const size_t total_len = kpi_mbuf_pkthdr_len(m);
        if (!d.running || !gem::pectin_ethernet_valid_length(total_len)) {
            kpi_mbuf_freem(m);
            kpi_ifnet_stat_increment_out(ifp, 0u, 0u, 1u);
            continue;
        }
        if (fresh) {
            kpi_bpf_tap_out(ifp, kDltEn10mb, m, nullptr, 0u);
            if (d.tx_frame_logs < kFrameLogMax) {
                uint8_t hdr[64];
                const size_t hl = total_len < sizeof(hdr) ? total_len : sizeof(hdr);
                if (kpi_mbuf_copydata(m, 0u, hl, hdr) == 0)
                    log_frame("TX", ++d.tx_frame_logs, hdr, static_cast<uint32_t>(hl),
                              static_cast<uint32_t>(total_len));
            }
        }
        switch (queue_frame(d, m, uint32_t(total_len))) {
        case Queued::sent:
            kpi_ifnet_stat_increment_out(ifp, 1u, total_len, 0u);
            break;
        case Queued::full:
            d.tx_held = m;
            return;
        case Queued::dropped:
            ++d.tx_drops;
            kpi_mbuf_freem(m);
            kpi_ifnet_stat_increment_out(ifp, 0u, 0u, 1u);
            break;
        }
    }
}

// Stop both DMA engines before the system powers off or restarts, so the
// controller writes no frame into memory that macOS has handed back.
void shutdown() noexcept {
    if (!g_drv || !g_drv->online) return;
    auto &d = *g_drv;
    platform::ScopedIoLock guard(d.tx_lock);
    d.running = false;
    d.mmio.wr32(kRegNcr, kNcrMpe | kNcrThalt);
    (void)pectin_iokit_wait_clear(&d.mmio.mapping(), kRegTsr, kTsrTgo, 2000, 10, now_usec, kpi_IODelay);
    d.mmio.wr32(kRegNcr, kNcrMpe);
    (void)d.mmio.rd32(kRegNcr);   // the write has reached RP1
}

void configure_interface(DriverState &d, ifnet_t interface) noexcept {
    const auto update = iface::pectin_ethernet_changes(d.running, d.promisc, kpi_ifnet_flags(interface));
    if (update.filter) {
        d.promisc = update.promiscuous;
        apply_mac_link_config(d.speed_mbps, d.full_duplex, d.promisc);
    }
    if (!update.engine) return;
    d.running = update.running;
    const uint32_t traffic = update.running ? (kNcrRe | kNcrTe) : kNcrThalt;
    d.mmio.wr32(kRegNcr, kNcrMpe | traffic);
    kpi_ifnet_set_flags(interface, update.running ? kIffRunning : 0, kIffRunning);
}

errno_t macb_ioctl(ifnet_t interface, unsigned long command, void *payload) noexcept {
    if (!g_drv) return 19;
    auto &d = *g_drv;
    const auto request = iface::pectin_ethernet_decode(command);
    switch (request.operation) {
        case iface::Operation::Delegate:
            return kpi_ether_ioctl(interface, static_cast<uint32_t>(command), payload);
        case iface::Operation::Media:
            return iface::pectin_ethernet_media(request, payload, d.link_up,
                                                {d.speed_mbps, d.full_duplex}, kpi_copyout);
        case iface::Operation::Flags:
            configure_interface(d, interface);
            break;
        case iface::Operation::Address:
            if (!payload) return 22;
            mem_copy(d.mac, static_cast<const uint8_t *>(payload) + iface::addressOffset, sizeof d.mac);
            write_mac_hw(d.mac);
            kpi_ifnet_set_lladdr(interface, d.mac, sizeof d.mac);
            break;
        case iface::Operation::Mtu:
            if (const unsigned size = iface::pectin_ethernet_mtu(payload)) {
                d.mtu = size;
                kpi_ifnet_set_mtu(interface, size);
            } else return 22;
            break;
        case iface::Operation::Acknowledge:
            break;
    }
    return 0;
}

/* =========================================================================
 * Interrupt-driven RX/TX, as Apple's Ethernet drivers run
 *   The handler masks the GEM and wakes the worker. The worker drains both rings with the
 *   GEM masked, then unmasks it and sleeps until the next interrupt or link check.
 * ========================================================================= */
void eth_interrupt(OSObject *, void *, IOService *, int) noexcept {
    auto &d = *g_drv;
    d.mmio.wr32(kRegIdr, kRxIrqs | kTxIrqs);
    (void)d.mmio.rd32(kRegImr);   // the GEM drops its level request before RP1 re-arms the line
    rp1::msi::acknowledge(rp1::msi::eth);
    kpi_IOSimpleLockLock(d.irq_lock);
    d.irq_pending = true;
    ++d.irqs;
    kpi_IOSimpleLockUnlock(d.irq_lock);
    (void)kpi_thread_wakeup_prim(&d.irq_pending, true, kThreadAwakened);
}

bool route_interrupt(DriverState &d) noexcept {
    if (!bootdev::pectin_boot_ethernet_interrupt() || !rp1::msi::prepare(rp1::base())) return false;
    if (!d.irq_lock) d.irq_lock = kpi_IOSimpleLockAlloc();
    auto *entry = kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/rp1-msi");
    auto *nub = entry ? static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry, "IOService")) : nullptr;
    if (!d.irq_lock || !nub) {
        if (entry) kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return false;
    }
    constexpr int vector = rp1::msi::ethVector;
    d.mmio.wr32(kRegIdr, 0xFFFFFFFFu);
    if (kpi_IOService_registerInterrupt(nub, vector, reinterpret_cast<OSObject *>(nub), eth_interrupt, nullptr)) {
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return false;
    }
    if (kpi_IOService_enableInterrupt(nub, vector) ||
        !rp1::msi::route(rp1::msi::eth, vector, rp1::msi::Trigger::level)) {
        kpi_IOService_disableInterrupt(nub, vector);
        kpi_IOService_unregisterInterrupt(nub, vector);
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
        return false;
    }
    return true;   // the interrupt keeps its reference to the nub
}

void wake_worker(DriverState &d) noexcept {
    if (!d.irq_lock) return;
    const bool prev = kpi_ml_set_interrupts_enabled(false);
    kpi_IOSimpleLockLock(d.irq_lock);
    d.irq_pending = true;
    kpi_IOSimpleLockUnlock(d.irq_lock);
    kpi_ml_set_interrupts_enabled(prev);
    (void)kpi_thread_wakeup_prim(&d.irq_pending, true, kThreadAwakened);
}

bool rings_have_work(const DriverState &d) noexcept {
    platform::dsb_ld();
    {
        // The input poller can take over the ring at a mode change.
        platform::ScopedIoLock guard(d.rx_lock);
        if (!__atomic_load_n(&d.rx_polled, __ATOMIC_ACQUIRE) && (d.rx_ring[d.rx_tail].low & gem::rx_owned))
            return true;
    }
    // Reclaim borrows tx_tail exclusively. The worker released irq_lock
    // before arming the GEM and rechecks irq_pending before sleeping.
    platform::ScopedIoLock guard(d.tx_lock);
    return d.tx_tail != d.tx_head && (d.tx_ring[d.tx_tail].status & gem::tx_owned);
}

// Unmask the GEM and sleep until it interrupts or until_us passes. Returns masked again.
void wait_for_interrupt(DriverState &d, uint64_t until_us) noexcept {
    constexpr uint32_t irqs = kRxIrqs | kTxIrqs;
    const uint32_t armed = __atomic_load_n(&d.rx_polled, __ATOMIC_ACQUIRE) ? kTxIrqs : irqs;
    bool prev = kpi_ml_set_interrupts_enabled(false);
    kpi_IOSimpleLockLock(d.irq_lock);
    d.irq_pending = false;
    kpi_IOSimpleLockUnlock(d.irq_lock);
    kpi_ml_set_interrupts_enabled(prev);
    d.mmio.wr32(kRegIer, armed);
    if (!rings_have_work(d)) {
        const uint64_t now = now_usec();
        uint64_t deadline = 0;
        kpi_nanoseconds_to_absolutetime((until_us > now ? until_us - now : 1) * 1000ULL, &deadline);
        uint64_t start = 0;
        kpi_clock_get_uptime(&start);
        int wait = kThreadAwakened;
        prev = kpi_ml_set_interrupts_enabled(false);
        kpi_IOSimpleLockLock(d.irq_lock);
        if (!d.irq_pending) wait = kpi_assert_wait_deadline(&d.irq_pending, kThreadUnint, start + deadline);
        kpi_IOSimpleLockUnlock(d.irq_lock);
        kpi_ml_set_interrupts_enabled(prev);
        if (wait == kThreadWaiting) (void)kpi_thread_block(nullptr);
    }
    d.mmio.wr32(kRegIdr, irqs);
}

void interrupt_worker_thread(void *) {
    auto &d = *g_drv;
    uint64_t last_phy_us = now_usec();
    for (;;) {
        const uint32_t status = d.mmio.rd32(kRegIsr);
        if (status) d.mmio.wr32(kRegIsr, status);
        const uint32_t rx_n = poll_rx_batch();
        uint32_t tx_n = 0u;
        {
            platform::ScopedIoLock guard(d.tx_lock);
            if (d.tx_tail != d.tx_head) tx_n = reclaim_tx_locked();
        }
        const uint64_t now = now_usec();
        const uint64_t phy_period = d.link_up ? 2000000ULL : 500000ULL;
        if (now - last_phy_us >= phy_period) {
            last_phy_us = now;
            poll_phy_link(true);
        }
        log_stats_if_due(now);
        if (rx_n || tx_n) continue;   // keep draining with the GEM masked
        wait_for_interrupt(d, last_phy_us + phy_period);
    }
}

bool is_gem_module(uint32_t mid) noexcept {
    const uint32_t id = mid >> 16;
    return id == 0x0007u || id == 0x0002u;
}

// Allocate the interface before assigning link options. The worker and
// hardware start only after ifnet_attach accepts the link-layer address.
bool publish_interface(DriverState &d) noexcept {
    static constexpr char identifier[] = "rp1-gem-en0";
    static constexpr uint8_t broadcast[] = {255, 255, 255, 255, 255, 255};
    ifnet_init_eparams network{};
    network.ver = kIfnetInitVersion2;
    network.len = sizeof network;
    network.flags = kIfnetInitInputPoll;
    network.input_poll = macb_input_poll;
    network.input_ctl = macb_input_ctl;
    network.name = "en";
    network.uniqueid = identifier;
    network.uniqueid_len = sizeof identifier - 1;
    network.type = kIftEther;
    network.family = kIfnetFamilyEther;
    network.softc = &d;
    network.ioctl = macb_ioctl;
    network.start = macb_start;
    network.framer = kpi_ether_frameout;
    network.demux = kpi_ether_demux;
    network.check_multi = kpi_ether_check_multi;
    network.add_proto = kpi_ether_add_proto;
    network.del_proto = kpi_ether_del_proto;
    network.broadcast_len = sizeof broadcast;
    network.broadcast_addr = broadcast;
    const auto allocated = kpi_ifnet_allocate_extended(&network, &d.ifp);
    if (allocated || !d.ifp) {
        klog("[pectin:ethernet] ifnet_allocate_extended(en0) failed: err=%d\n", allocated);
        return false;
    }

    constexpr auto flags = kIffRunning | kIffSimplex | kIffBroadcast | kIffMulticast;
    constexpr auto checksums = kIfnetCsumIp | kIfnetCsumTcp | kIfnetCsumTcp6 |
                               kIfnetCsumUdp | kIfnetCsumUdp6 | kIfnetRxCsum;
    const auto interface = d.ifp;
    const auto rate = d.link_up ? uint64_t(d.speed_mbps) * 1000000 : 0;
    kpi_ifnet_set_mtu(interface, d.mtu);
    kpi_ifnet_set_addrlen(interface, sizeof d.mac);
    kpi_ifnet_set_hdrlen(interface, gem::header_bytes);
    kpi_ifnet_set_baudrate(interface, rate);
    kpi_ifnet_set_flags(interface, flags, 0xffff);
    kpi_ifnet_set_offload(interface, checksums | kIfnetVlanMtu);

    sockaddr_dl address{};
    address.sdl_len = sizeof address;
    address.sdl_family = kAfLink;
    address.sdl_type = network.type;
    address.sdl_alen = sizeof d.mac;
    mem_copy(address.sdl_data, d.mac, sizeof d.mac);
    const auto attached = kpi_ifnet_attach(interface, &address);
    if (attached) {
        klog("[pectin:ethernet] ifnet_attach(en0) failed: err=%d\n", attached);
        return false;
    }
    kpi_bpfattach(interface, kDltEn10mb, gem::header_bytes);
    return true;
}

}  // namespace

void prepare_boot_mac() noexcept {
    if (g_boot_mac_valid) return;
    uint8_t mac[6]{};
    uint32_t response = 0u;
    /* 1. GET_BOARD_MAC_ADDRESS via VideoCore mailbox (present on newer 2025/2026 EEPROMs). */
    if (mbox::pectin_mailbox_prepare() && mbox::pectin_mailbox_board_mac(mac, &response) &&
        (response & 0x80000000u) != 0u && (response & 0xFFFFu) >= 6u &&
        cache_boot_mac(mac, "VideoCore firmware")) {
        klog("[pectin:ethernet] GET_BOARD_MAC_ADDRESS response=0x%08x\n", response);
        return;
    }
    klog("[pectin:ethernet] No valid VideoCore MAC (tag response=0x%08x)\n", response);

    /* 2. Firmware FDT ethernet@100000 local-mac-address (patched by ALL Pi 5 / CM5 EEPROMs,
     * including 2024 CM5 firmware where mailbox tag 0x00010003 is unavailable). */
    if (bootdev::pectin_boot_ethernet_mac(mac) && cache_boot_mac(mac, "firmware FDT")) {
        return;
    }

    /* 3. Live RP1 GEM SA1 registers (programmed by PXE/netboot). */
    MmioRegion gem;
    const auto base=rp1::base();
    if (base && gem.map(base+0x100000,0x1000) && is_gem_module(gem.rd32(kRegMid)) &&
        cache_gem_mac(gem)) return;

    /* 4. Deterministic fallback from /chosen/unique-chip-id so TimeSync/clocksyncd/WindowServer
     * can never deadlock waiting for a built-in en0 IOMACAddress on unusual/headless firmware. */
    IORegistryEntry *chosen = kpi_IOBSDRegistryEntryForDeviceTree("/chosen");
    if (chosen) {
        OSObject *prop = kpi_IORegistryEntry_copyProperty(chosen, "unique-chip-id");
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(chosen));
        if (prop) {
            if (kpi_OSMetaClassBase_metaCast(prop, "OSData")) {
                const auto *data = reinterpret_cast<const OSData *>(prop);
                const auto *bytes = static_cast<const uint8_t *>(kpi_OSData_getBytesNoCopy(data));
                if (bytes && kpi_OSData_getLength(data) >= 3u) {
                    const uint8_t derived[6] = {0x02u, 0x27u, 0x12u, bytes[2], bytes[1], bytes[0]};
                    (void)cache_boot_mac(derived, "OTP serial fallback");
                }
            }
            kpi_OSObject_release(prop);
        }
    }
}

bool register_ethernet() noexcept {
    if (g_drv && g_drv->online) return true;
    if (!rp1::base()) return false;

    g_drv = static_cast<DriverState *>(kpi_IOMallocData(sizeof(DriverState)));
    if (!g_drv) return false;
    mem_zero(g_drv, sizeof(DriverState));

    g_drv->rp1_bar1_pa = rp1::base();
    const uint64_t gem_phys = g_drv->rp1_bar1_pa + 0x100000ULL;
    if (!g_drv->mmio.map(gem_phys, 0x4000u)) {
        klog("[pectin:ethernet] failed to map RP1 GEM MMIO @ 0x%llx\n",
             static_cast<unsigned long long>(gem_phys));
        return false;
    }

    const uint32_t mid = g_drv->mmio.rd32(kRegMid);
    const uint32_t dcfg1 = g_drv->mmio.rd32(kRegDcfg1);
    const uint32_t dcfg6 = g_drv->mmio.rd32(kRegDcfg6);
    const uint32_t prev_rbqp = g_drv->mmio.rd32(gem::rx_base);
    const uint32_t prev_rbqph = g_drv->mmio.rd32(gem::rx_upper);
    const uint32_t prev_dmacfg = g_drv->mmio.rd32(kRegDmacfg);

    klog("[pectin:ethernet] RP1 GEM MID=0x%08x DCFG1=0x%08x DCFG6=0x%08x prev(RBQP=0x%x:%08x DMACFG=0x%08x)\n",
         mid, dcfg1, dcfg6, prev_rbqph, prev_rbqp, prev_dmacfg);

    if (!is_gem_module(mid)) {
        klog("[pectin:ethernet] RP1 PCIe link/GEM not present (MID=0x%08x) -> skipping\n", mid);
        return false;
    }

    if (!g_boot_mac_valid) {
        if (!cache_gem_mac(g_drv->mmio)) {
            klog("[pectin:ethernet] No valid hardware MAC; skipping BSD en0 attachment\n");
            return false;
        }
        pectin_ethernet_publish_mac(g_boot_mac);
    }
    mem_copy(g_drv->mac, g_boot_mac, sizeof(g_drv->mac));

    g_drv->tx_lock = kpi_IOLockAlloc();
    g_drv->mdio_lock = kpi_IOLockAlloc();
    g_drv->rx_lock = kpi_IOLockAlloc();
    if (!g_drv->tx_lock || !g_drv->mdio_lock || !g_drv->rx_lock) return false;

    /* Route ALL RP1 64-bit DMA through 0x10_0000_0000 (bcm2712-rpi-5-b.dts inbound RP1 1x->PCIe 1x
     * -> RC_BAR4 64 GiB @ 0x10_0000_0000 -> Host 0x0), eliminating the 0x80000000..0xBFFFFFFF hole! */
    g_drv->dma_hi_mask = 0x1000000000ULL;

    /* Halt GEM cleanly, keep MDIO management enabled */
    g_drv->mmio.wr32(kRegNcr, kNcrMpe | kNcrClrstat);
    g_drv->mmio.wr32(kRegIdr, 0xFFFFFFFFu);
    (void)g_drv->mmio.rd32(kRegIsr);
    g_drv->mmio.wr32(kRegTsr, 0xFFFFFFFFu);
    g_drv->mmio.wr32(kRegRsr, 0xFFFFFFFFu);
    g_drv->mmio.wr32(kRegUsrio, 1u); /* RGMII */
    g_drv->mmio.wr32(kRegNcfgr, gem::mdc_div96);

    /* RP1 clk_eth (RGMII TXC) + clk_eth_tsu, then pulse the PHY reset line like Linux does */
    rp1_eth_clocks_setup();
    const uint32_t id_before = (static_cast<uint32_t>(mdio_read(g_phy_addr, kMiiPhyId1) & 0xFFFF) << 16) |
                               static_cast<uint32_t>(mdio_read(g_phy_addr, kMiiPhyId2) & 0xFFFF);
    (void)phy_hw_reset();
    PhyPort phy_port{*g_drv};
    const auto mdio = gem::mdio(phy_port);
    const auto [address, phy_id, responding] = gem::pectin_ethernet_probe(&mdio, g_phy_addr);
    g_phy_addr = address;
    g_drv->phy_ok = responding;
    g_drv->phy_ok_known = true;
    klog("[pectin:ethernet] BCM54213PE PHY@%u ID=%04x:%04x (before reset %04x:%04x, expect 600d:84a2) %s "
         "MAC=%02x:%02x:%02x:%02x:%02x:%02x dmaHi=0x%llx\n",
         g_phy_addr, phy_id >> 16, phy_id & 0xFFFFu, id_before >> 16, id_before & 0xFFFFu,
         g_drv->phy_ok ? "OK" : "NOT RESPONDING",
         g_drv->mac[0], g_drv->mac[1], g_drv->mac[2],
         g_drv->mac[3], g_drv->mac[4], g_drv->mac[5],
         static_cast<unsigned long long>(g_drv->dma_hi_mask));
    if (g_drv->phy_ok) {
        phy_configure();
    }

    /* Allocate 64-bit DMA rings & pre-arm 256 zero-copy RX mbufs */
    if (!init_rings()) {
        klog("[pectin:ethernet] ring allocation failed!\n");
        return false;
    }

    /* Program RP1 line-rate AXI pipelining (rp1.dtsi: ar2r=8, aw2w=8, aw2b_fill=1) & DMACFG BEFORE ring bases! */

    const auto rx = to_rp1_dma(g_drv->physical[gem::receive]);
    const auto tx = to_rp1_dma(g_drv->physical[gem::transmit]);
    QueueRegisters registers{g_drv->mmio};
    const auto parked = to_rp1_dma(g_drv->physical[gem::parked]);
    const auto dmacfg = gem::program(registers, rx, tx, parked, dcfg6, kRxBufSize);
    klog("[pectin:ethernet] Rings rx_dma=0x%llx tx_dma=0x%llx DMACFG=0x%08x\n",
         static_cast<unsigned long long>(rx), static_cast<unsigned long long>(tx), dmacfg);

    /* Program MAC address & multicast hash filter */
    write_mac_hw(g_drv->mac);
    g_drv->mmio.wr32(kRegHrb, 0xFFFFFFFFu);
    g_drv->mmio.wr32(kRegHrt, 0xFFFFFFFFu);

    /* Configure GEM_NCFGR for 1000FD until the PHY reports the real result. Autoneg was just
     * restarted in phy_configure(), so the link is normally still down here; the worker
     * polls BMSR every 500 ms, reprograms NCFGR to the negotiated speed and posts KEV_DL_LINK_ON. */
    g_drv->mtu = 1500u;
    g_drv->speed_mbps = 1000u;
    g_drv->full_duplex = true;
    apply_mac_link_config(1000u, true, false);
    {
        /* Non-blocking initial PHY poll; 1000BASE-T autoneg takes ~2-3 s and the
         * worker checks BMSR every 500 ms and posts KEV_DL_LINK_ON. */
        poll_phy_link(false);
    }

    // Every Pi 5 family tree wires the GEM interrupt; without it en0 does not appear.
    if (!route_interrupt(*g_drv)) {
        klog("[pectin:ethernet] interrupt not routed, Ethernet stays off\n");
        return false;
    }
    if (!publish_interface(*g_drv)) return false;

    /* Enable the GEM RX + TX engines and start the interrupt worker */
    g_drv->running = true;
    g_drv->mmio.wr32(kRegNcr, kNcrMpe | kNcrRe | kNcrTe);
    g_drv->online = true;
    g_drv->last_stats_us = now_usec();
    pectin_ethernet_publish_link(g_drv->link_up, g_drv->speed_mbps);
    if (g_drv->link_up) post_link_event(true);
    if (!kpi_IOCreateThread(interrupt_worker_thread, nullptr)) {
        klog("[pectin:ethernet] worker thread failed to start\n");
        return false;
    }

    klog("[pectin:ethernet] ONLINE! en0 (RP1 Cadence GEM 64-bit DMA, %u/%u uncached rings, HW CSUM, AMP=0x10808) "
         "link=%s %uMbps %s phy=%s\n",
         kRxRingSize, kTxRingSize,
         g_drv->link_up ? "UP" : "NEGOTIATING", g_drv->speed_mbps,
         g_drv->full_duplex ? "FD" : "HD", g_drv->phy_ok ? "ok" : "ABSENT");
    return true;
}


bool get_mac_address(uint8_t out_mac[6]) noexcept {
    if (!out_mac || !g_boot_mac_valid) return false;
    const uint8_t *mac = (g_drv && g_drv->online) ? g_drv->mac : g_boot_mac;
    mem_copy(out_mac, mac, sizeof(g_boot_mac));
    return true;
}

// The two installed methods need live MAC state. XNU calls them directly.
// The startup path borrows this immutable record before the MAC worker starts.
struct EthernetHooks {
    uint32_t slots[12];
    decltype(&power::join) join;
    void (*shutdown)(void *, uint32_t) noexcept;
    void *(*ifnet)(const void *) noexcept;
};
static_assert(sizeof(EthernetHooks) == 72 && offsetof(EthernetHooks, join) == 48);
static_assert(offsetof(EthernetHooks, shutdown) == 56 && offsetof(EthernetHooks, ifnet) == 64);

extern "C" constexpr EthernetHooks pectin_ethernet_hooks = {
    {
        kpi::kVtableSlotsIOService, kpi::kVtableSlotsIOEthernetInterface,
        kpi::kSlotDtorD1, kpi::kSlotDtorD0, kpi::kSlotGetMetaClass, kpi::kSlotSystemWillShutdown,
        kpi::kSlotEthIsPrimary, kpi::kSlotEthIsRegistered, kpi::kSlotEthGetController,
        kpi::kSlotEthGetNamePrefix, kpi::kSlotEthGetUnitNumber, kpi::kSlotEthGetIfnet,
    },
    power::join,
    [](void *self, uint32_t specifier) noexcept {
        if (power::stopping(specifier)) shutdown();
        kpi_IOService_systemWillShutdown(static_cast<IOService *>(self), specifier);
    },
    [](const void *) noexcept -> void * {
        return (g_drv && g_drv->online) ? static_cast<void *>(g_drv->ifp) : nullptr;
    },
};
static_assert(kpi::kSlotMetaClassAlloc == 21 && kpi::kVtableSlotsOSMetaClass == 30);
static_assert([] {
    const auto &slots = pectin_ethernet_hooks.slots;
    for (unsigned i = 2; i < 12; ++i) {
        if (i < 6 && slots[i] >= slots[0]) return false;
        if (i != 5 && slots[i] >= slots[1]) return false;
    }
    return true;
}());

}  // namespace pectin::eth
