/* Native camera adapter checks. Portable register, image and UVC cases live in
 * crates/driver-camera/src/{tests,uvc/tests}.rs. */
#include "../../drivers/i2c/designware.hpp"
#include "../../drivers/camera/cam_rp1_regs.hpp"
#include "../../drivers/camera/cam_uvc_proto.hpp"

#include <assert.h>
#include <cstring>
#include <map>
#include <utility>
#include <vector>

namespace {

using namespace pectin::i2c;
using namespace pectin::cam;
using namespace pectin::cam::uvc;

void noop_delay_us(uint32_t) noexcept {}

/* =========================================================================
 * Mock Synopsys DesignWare I2C Controller with attached virtual I2C slaves
 * ========================================================================= */
struct MockI2cSlave {
    bool reg8_mode = false;
    std::map<uint16_t, uint8_t> regs;
};

struct MockDwI2cBus {
    uint32_t con = 0u;
    uint32_t tar = 0u;
    uint32_t enable = 0u;
    uint32_t ss_hcnt = 0u, ss_lcnt = 0u;
    uint32_t fs_hcnt = 0u, fs_lcnt = 0u;
    uint32_t sda_hold = 0u, spklen = 0u;
    uint32_t raw_intr = 0u;
    uint32_t tx_abrt_src = 0u;

    std::map<uint8_t, MockI2cSlave> slaves;
    std::vector<uint8_t> cur_tx;
    std::vector<uint8_t> rx_fifo;
    size_t rx_head = 0u;
    uint16_t read_cursor = 0u;
    bool have_addr = false;
    uint32_t restart_seen = 0u;
    uint32_t stop_seen = 0u;

    void flush_write() {
        auto it = slaves.find(static_cast<uint8_t>(tar & 0x7Fu));
        if (it == slaves.end()) {
            raw_intr |= kDwIntrTxAbrt;
            tx_abrt_src |= 1u; /* ABRT_7B_ADDR_NOACK */
            cur_tx.clear();
            return;
        }
        MockI2cSlave &sl = it->second;
        const size_t addr_len = sl.reg8_mode ? 1u : 2u;
        if (cur_tx.size() >= addr_len) {
            const uint16_t reg = sl.reg8_mode
                                     ? static_cast<uint16_t>(cur_tx[0])
                                     : static_cast<uint16_t>((static_cast<uint16_t>(cur_tx[0]) << 8) | cur_tx[1]);
            read_cursor = reg;
            have_addr = true;
            for (size_t i = addr_len; i < cur_tx.size(); ++i) {
                sl.regs[static_cast<uint16_t>(reg + (i - addr_len))] = cur_tx[i];
            }
        }
        cur_tx.clear();
    }

    uint32_t rd32(uint32_t off) noexcept {
        switch (off) {
            case kDwIcCon:          return con;
            case kDwIcTar:          return tar;
            case kDwIcEnable:       return enable;
            case kDwIcEnableStatus: return enable & 1u;
            case kDwIcRawIntrStat:  return raw_intr;
            case kDwIcTxAbrtSource: return tx_abrt_src;
            case kDwIcClrIntr:
                raw_intr = 0u;
                tx_abrt_src = 0u;
                return 0u;
            case kDwIcClrTxAbrt:
                raw_intr &= ~kDwIntrTxAbrt;
                tx_abrt_src = 0u;
                return 0u;
            case kDwIcStatus: {
                uint32_t st = kDwStatusTfnf | kDwStatusTfe;
                if (rx_head < rx_fifo.size()) st |= kDwStatusRfne;
                return st;
            }
            case kDwIcDataCmd: {
                assert(rx_head < rx_fifo.size());
                const uint8_t b = rx_fifo[rx_head++];
                if (rx_head == rx_fifo.size()) {
                    rx_fifo.clear();
                    rx_head = 0u;
                }
                return b;
            }
            default: return 0u;
        }
    }

    void wr32(uint32_t off, uint32_t val) noexcept {
        switch (off) {
            case kDwIcCon:       con = val; break;
            case kDwIcTar:       tar = val; break;
            case kDwIcEnable:    enable = val & 1u; break;
            case kDwIcSsSclHcnt: ss_hcnt = val; break;
            case kDwIcSsSclLcnt: ss_lcnt = val; break;
            case kDwIcFsSclHcnt: fs_hcnt = val; break;
            case kDwIcFsSclLcnt: fs_lcnt = val; break;
            case kDwIcSdaHold:   sda_hold = val; break;
            case kDwIcFsSpklen:  spklen = val; break;
            case kDwIcDataCmd: {
                if (val & kDwCmdRestart) ++restart_seen;
                if (val & kDwCmdRead) {
                    if (!cur_tx.empty()) flush_write();
                    auto it = slaves.find(static_cast<uint8_t>(tar & 0x7Fu));
                    if (it == slaves.end()) {
                        raw_intr |= kDwIntrTxAbrt;
                        tx_abrt_src |= 1u;
                    } else {
                        const uint8_t b = it->second.regs.count(read_cursor)
                                              ? it->second.regs[read_cursor]
                                              : 0u;
                        ++read_cursor;
                        rx_fifo.push_back(b);
                    }
                } else {
                    cur_tx.push_back(static_cast<uint8_t>(val & 0xFFu));
                }
                if (val & kDwCmdStop) {
                    ++stop_seen;
                    if (!cur_tx.empty()) flush_write();
                    have_addr = false;
                }
                break;
            }
            default: break;
        }
    }
};

/* =========================================================================
 * Mock D-PHY & CSI-2 Register File
 * ========================================================================= */
struct MockDphyBus {
    std::vector<std::pair<uint32_t, uint32_t>> log;
    uint32_t tst_ctrl0 = 0u;
    uint32_t tst_ctrl1 = 0u;
    uint8_t latched_addr = 0u;
    std::map<uint8_t, uint8_t> test_regs;

    uint32_t rd32(uint32_t off) const noexcept {
        if (off == kDphyPhyTstCtrl0) return tst_ctrl0;
        if (off == kDphyPhyTstCtrl1) {
            auto it = test_regs.find(latched_addr);
            const uint8_t rd = (it != test_regs.end()) ? it->second : 0u;
            return (tst_ctrl1 & ~0xFF00u) | (static_cast<uint32_t>(rd) << 8);
        }
        return 0u;
    }

    void wr32(uint32_t off, uint32_t val) noexcept {
        log.push_back({off, val});
        if (off == kDphyPhyTstCtrl1) {
            tst_ctrl1 = val;
        } else if (off == kDphyPhyTstCtrl0) {
            const bool prev_clk = (tst_ctrl0 & kDphyTstCtrl0Clk) != 0u;
            const bool new_clk  = (val & kDphyTstCtrl0Clk) != 0u;
            const bool testen   = (tst_ctrl1 & kDphyTstCtrl1TestEn) != 0u;
            /* Falling edge with TESTEN=1 latches address; rising edge with TESTEN=0 writes data */
            if (prev_clk && !new_clk && testen) {
                latched_addr = static_cast<uint8_t>(tst_ctrl1 & 0xFFu);
            } else if (!prev_clk && new_clk && !testen) {
                test_regs[latched_addr] = static_cast<uint8_t>(tst_ctrl1 & 0xFFu);
            }
            tst_ctrl0 = val;
        }
    }
};

struct MockCsi2Bus {
    std::vector<std::pair<uint32_t, uint32_t>> writes;
    uint32_t status = 1u << 4; // Channel 0 frame end
    uint32_t rd32(uint32_t off) const noexcept { return off == kCsi2Status ? status : 0u; }
    void wr32(uint32_t off, uint32_t val) noexcept {
        if (off == kCsi2Status) status &= ~val;
        else writes.push_back({off, val});
    }
};

/* =========================================================================
 * Test (a): DW-I2C timing, NACK/TX_ABRT and recovery through native callbacks
 * ========================================================================= */
void test_dw_i2c_framing() {
    MockDwI2cBus bus{};
    bus.slaves[0x10u] = MockI2cSlave{false, {}};
    bus.slaves[0x0Cu] = MockI2cSlave{true, {{0x02u, 0xA5u}}};

    DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us, kRp1ClkSysHz);
    assert(i2c.init(false));
    // Independent 200 MHz counts from the original DesignWare calculation.
    assert(bus.ss_hcnt == 843u && bus.ss_lcnt == 1139u);
    assert(bus.fs_hcnt == 163u && bus.fs_lcnt == 319u);
    assert(bus.spklen == 10u && bus.sda_hold == 60u);

    /* Exercise the native callbacks and recovery through the production probe. */
    SensorProbeResult result{};
    assert(!probe_known_sensors(i2c, result));
    assert((i2c.last_abort_source() & 1u) != 0u);
    bus.slaves[0x10u].regs[0x0000u] = 0x02u;
    bus.slaves[0x10u].regs[0x0001u] = 0x19u;
    assert(probe_known_sensors(i2c, result));
    assert(result.id == SensorId::Imx219 && result.raw_id_reg == 0x0219u);
    assert(i2c.last_abort_source() == 0u);
    assert(bus.restart_seen >= 1u);
    assert(bus.stop_seen >= 2u);
}

/* =========================================================================
 * Test (b): Native sensor table dispatch and IMX219 programming
 * ========================================================================= */
CameraLayout test_sensor_probe_and_imx219() {
    CameraLayout layout{};

    /* 1. Empty bus -> probe returns false cleanly */
    {
        MockDwI2cBus bus{};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(!probe_known_sensors(i2c, res));
        assert(res.id == SensorId::None);
    }

    /* 2. IMX219 probe + full mode init (1640x1232 & 1280x720) */
    {
        MockDwI2cBus bus{};
        bus.slaves[0x10u] = MockI2cSlave{false, {{0x0000u, 0x02u}, {0x0001u, 0x19u}}};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(probe_known_sensors(i2c, res));
        assert(res.id == SensorId::Imx219);
        assert(res.raw_id_reg == 0x0219u);
        assert(res.entry->full_mode_init_ready);

        /* Configure mode 0: 1640x1232@30 */
        constexpr size_t count = sizeof(kImx219Modes) / sizeof(kImx219Modes[0]);
        const auto first = pectin_camera_configure(&i2c.master, res.id, kImx219Modes, count, 0, false);
        assert(first.status == I2cStatus::Ok);
        layout = first.layout;
        auto &r = bus.slaves[0x10u].regs;
        assert(r[kImx219RegModeSelect] == 0x00u); /* stays in standby */
        assert(r[kImx219RegCsiLaneMode] == 0x01u); /* 2-lane */
        assert(r[0x018Cu] == 0x0Au && r[0x018Du] == 0x0Au); /* RAW10 */
        assert(r[kImx219RegOppxckDiv] == 10u);
        auto word = [&](uint16_t reg) { return r[reg] * 256u + r[reg + 1]; };
        assert(word(kImx219RegExckFreq) == 24u * 256);
        assert(word(kImx219RegPllVtMpy) == 57);
        assert(word(kImx219RegPllOpMpy) == 114);
        assert(word(kImx219RegDigitalGain) == 256);
        assert(r[0x30eb] == 9 && r[0x479b] == 14);
        assert(((static_cast<uint16_t>(r[0x016Cu]) << 8) | r[0x016Du]) == 1640u);
        assert(((static_cast<uint16_t>(r[0x016Eu]) << 8) | r[0x016Fu]) == 1232u);
        assert(((static_cast<uint16_t>(r[0x0160u]) << 8) | r[0x0161u]) == 1763u);
        assert(((static_cast<uint16_t>(r[0x0162u]) << 8) | r[0x0163u]) == 3448u);
        assert(r[kImx219RegBinningH] == 1u && r[kImx219RegBinningV] == 1u);

        /* Configure mode 1: 1280x720@30 with test pattern bars */
        const auto second = pectin_camera_configure(&i2c.master, res.id, kImx219Modes, count, 1, true);
        assert(second.status == I2cStatus::Ok);
        assert(((static_cast<uint16_t>(r[0x016Cu]) << 8) | r[0x016Du]) == 1280u);
        assert(((static_cast<uint16_t>(r[0x016Eu]) << 8) | r[0x016Fu]) == 720u);
        assert(((static_cast<uint16_t>(r[0x0164u]) << 8) | r[0x0165u]) == 360u);
        assert(((static_cast<uint16_t>(r[0x0166u]) << 8) | r[0x0167u]) == 360u + 2560u - 1u);
        assert(((static_cast<uint16_t>(r[0x0600u]) << 8) | r[0x0601u]) == 2u);
    }

    /* 3. OV5647 (v1) */
    {
        MockDwI2cBus bus{};
        bus.slaves[0x36u] = MockI2cSlave{false, {{0x300Au, 0x56u}, {0x300Bu, 0x47u}}};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(probe_known_sensors(i2c, res));
        assert(res.id == SensorId::Ov5647 && res.raw_id_reg == 0x5647u);
    }

    /* 4. IMX708 (v3) + DW9807 VCM */
    {
        MockDwI2cBus bus{};
        bus.slaves[0x1Au] = MockI2cSlave{false, {{0x0016u, 0x07u}, {0x0017u, 0x08u}}};
        bus.slaves[0x0Cu] = MockI2cSlave{true,  {{0x02u, 0x00u}}};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(probe_known_sensors(i2c, res));
        assert(res.id == SensorId::Imx708 && res.raw_id_reg == 0x0708u && res.vcm_present);
    }

    /* 5. IMX477 (HQ) */
    {
        MockDwI2cBus bus{};
        bus.slaves[0x1Au] = MockI2cSlave{false, {{0x0016u, 0x04u}, {0x0017u, 0x77u}}};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(probe_known_sensors(i2c, res));
        assert(res.id == SensorId::Imx477 && res.raw_id_reg == 0x0477u && !res.vcm_present);
    }

    /* 6. IMX296 (GS) color (0x4a00) and monochrome (0xca00) */
    for (int mono = 0; mono <= 1; ++mono) {
        MockDwI2cBus bus{};
        const uint8_t hi = mono ? 0xCAu : 0x4Au;
        bus.slaves[0x1Au] = MockI2cSlave{false, {{0x3148u, 0x00u}, {0x3149u, hi}}};
        DwI2cMaster<MockDwI2cBus, void (*)(uint32_t) noexcept> i2c(bus, noop_delay_us);
        assert(i2c.init(false));
        SensorProbeResult res{};
        assert(probe_known_sensors(i2c, res));
        assert(res.id == SensorId::Imx296 && res.mono == (mono == 1));
    }

    return layout;
}

/* =========================================================================
 * Test (c): D-PHY hsfreqrange lookup, LP-11 sequencing, and CSI-2 DMA latch
 * ========================================================================= */
void test_dphy_and_csi2(CameraLayout layout) {
    uint8_t code = 0u;

    /* Verify D-PHY start sequence & test-bus write of (0x29 << 1) = 0x52 to reg 0x44 */
    MockDphyBus dphy{};
    MockCsi2Bus mipi{}, startup{};
    const CameraReceiver receiver{
        camera_bus(mipi), camera_bus(dphy, noop_delay_us), camera_bus(startup),
    };
    CameraSetup setup{{0x12345670ULL, layout.stride, layout.bytes}, 2u, 0x800001c8u, 1640u, 1232u, kMipiDtRaw10};
    assert(!pectin_camera_receiver_start(&receiver, &setup, &code).ready);
    assert(dphy.log.empty());
    setup.mhz = 456u;
    const auto armed = pectin_camera_receiver_start(&receiver, &setup, &code);
    assert(armed.ready);
    assert(code == 0x29u);
    assert(dphy.test_regs[kDphyTestRegHsRxLane0] == static_cast<uint8_t>(0x29u << 1));
    /* Final writes must release PHY_SHUTDOWNZ=1, DPHY_RSTZ=1, RESETN=0xffffffff */
    assert(dphy.log.size() >= 10u);
    assert(dphy.log[dphy.log.size() - 3] == std::make_pair(kDphyPhyShutdownZ, 1u));
    assert(dphy.log[dphy.log.size() - 2] == std::make_pair(kDphyDphyRstZ, 1u));
    assert(dphy.log[dphy.log.size() - 1] == std::make_pair(kDphyResetN, 0xFFFFFFFFu));

    /* Verify CSI-2 16-byte shifted 64-bit RP1 DMA programming & ADDR1-before-ADDR0 latch order */
    MockCsi2Bus csi2{};
    const uint32_t stride = layout.stride;
    const uint32_t frame_sz = stride * 1232u;
    assert(stride == 2048u + 64u); /* 1640*5/4 = 2050 -> aligned up to 64B = 2112 */
    const CameraTarget slots[2] = {{}, setup.first};
    const auto io = camera_bus(csi2);
    const CameraRing ring{
        slots,
        [](const void *) noexcept { return 0u; },
        [](const void *context, uint32_t index) noexcept { return static_cast<const CameraTarget *>(context)[index]; },
    };
    (void)pectin_camera_advance(&io, &ring);
    assert(csi2.writes.size() == 4u);
    assert(csi2.writes[0] == std::make_pair(csi2_ch_stride(0u), stride >> 4));
    assert(csi2.writes[1] == std::make_pair(csi2_ch_length(0u), frame_sz >> 4));
    assert(csi2.writes[2] == std::make_pair(csi2_ch_addr1(0u), 0x1u));
    assert(csi2.writes[3] == std::make_pair(csi2_ch_addr0(0u), 0x01234567u));

    constexpr uint32_t ctrl = 0x2000f581u;

    /* Check that CH_CTRL is written before the ADDR0 latch. */
    csi2.writes.clear();
    const uint32_t armed_ctrl = armed.control;
    /* Skip the three idle writes and IRQ mask, control and QoS setup.
     * The mock consumes the W1C status write separately. */
    constexpr size_t prefix = 6u;
    if (startup.writes.size() >= prefix)
        csi2.writes.assign(startup.writes.begin() + prefix, startup.writes.end());
    assert(armed_ctrl == ctrl);
    assert(csi2.writes.size() == 7u);
    assert(csi2.writes[0] == std::make_pair(csi2_ch_comp_ctrl(0u), 0u));
    assert(csi2.writes[1] == std::make_pair(csi2_ch_frame_size(0u), (1232u << 16) | 1640u));
    assert(csi2.writes[2] == std::make_pair(csi2_ch_ctrl(0u), ctrl));
    assert(csi2.writes[3] == std::make_pair(csi2_ch_stride(0u), stride >> 4));
    assert(csi2.writes[4] == std::make_pair(csi2_ch_length(0u), frame_sz >> 4));
    assert(csi2.writes[5] == std::make_pair(csi2_ch_addr1(0u), 0x1u));
    assert(csi2.writes[6] == std::make_pair(csi2_ch_addr0(0u), 0x01234567u));

    /* Both low-address commits must target the selected channel. */
    for (unsigned channel : {0u, 1u}) {
        csi2.writes.clear();
        const CameraReceiver stop{receiver.mipi, receiver.phy, camera_bus(csi2)};
        pectin_camera_receiver_stop(&stop, channel, /*streaming=*/false);
        assert(csi2.writes.size() == 3);
        assert(csi2.writes.front() == std::make_pair(csi2_ch_ctrl(channel), 8u));
        for (size_t i = 1; i < csi2.writes.size(); ++i)
            assert(csi2.writes[i] == std::make_pair(csi2_ch_addr0(channel), 0u));
    }
}

// Exercise the native pointer and geometry guards and the packed capture
// record used by the UVC pump. Six half-resolution patches are checked in Rust.
void test_capture_buffers() {
    IspStats stats{};
    uint8_t half_output[16 * 4]{};
    uint8_t raw[64 * 8]{};
    UvcFramePlan half{0, 8, 4, UvcConversion::Half};
    UvcCapture invalid{nullptr, 1, 64, 16, 8};
    assert(!pectin_camera_convert(&half, &invalid, 0, half_output, 256, 256, 0, &stats));
    half.width = 3;
    invalid.data = raw;
    invalid.width = 6;
    assert(!pectin_camera_convert(&half, &invalid, 0, half_output, 256, 256, 0, &stats));

    // Full-resolution 64x32 mid-gray RAW10, padded to 128 bytes per row.
    constexpr uint32_t width = 64, height = 32, stride = 128;
    std::vector<uint8_t> patch(stride * height);
    for (size_t y = 0; y < height; ++y) {
        for (size_t group = 0; group < width / 4; ++group)
            std::memset(&patch[y * stride + group * 5], 100, 4);
    }
    std::vector<uint8_t> yuy2(width * height * 2);
    const UvcFramePlan plan{0, width, height, UvcConversion::Full};
    const UvcCapture capture{patch.data(), 1, stride, width, height};
    assert(pectin_camera_convert(&plan, &capture, 0, yuy2.data(), 256, 256, 16, &stats));
    assert(stats.samples > 0u);
    assert(stats.mean_r == 100u && stats.mean_g == 100u && stats.mean_b == 100u);
    // BT.601 studio-range luma for RGB(100,100,100) is 102 before brightness.
    assert(stats.mean_y == 118u && yuy2[0] == 118u);
    assert(yuy2[1] == 128u && yuy2[3] == 128u);
}

// Exercise the installed descriptors, native string pointers and packed
// probe/commit exchange. The complete EP0 state machine runs directly in Rust.
void test_usb_records() {
    UvcDeviceState dev{}, second{};
    dev.init(0u, "Raspberry Pi Camera (CAM0)", "PI5-CAM0-CSI");
    second.init(1u, "Raspberry Pi Camera (CAM1)", "PI5-CAM1-CSI");
    assert(dev.desc.device[10] == 1 && dev.desc.device[11] == 0xc0);
    assert(second.desc.device[10] == 2 && second.desc.device[11] == 0xc0);

    uint8_t buf[256]{};
    uint32_t out_len = 0;
    UvcControlSideEffects fx{};
    for (uint8_t index = 0; index <= 3; ++index) {
        const UsbSetupPacket setup{0x80, 6, static_cast<uint16_t>(0x0300 | index), 0x0409, 64};
        assert(dev.handle_ep0(setup, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && out_len >= 4);
        assert(buf[0] == out_len && buf[1] == 3);
    }
    UvcStreamingControl control{};
    control.bFormatIndex = 1;
    control.bFrameIndex = 2;
    control.dwFrameInterval = 333333;
    std::memcpy(buf, &control, sizeof(control));
    const UsbSetupPacket probe{0x21, 1, 0x0100, 1, 26};
    assert(dev.handle_ep0(probe, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && !fx.commit_changed);
    const UsbSetupPacket read{0xa1, 0x81, 0x0100, 1, 26};
    assert(dev.handle_ep0(read, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && out_len == 26);
    UvcStreamingControl reply{};
    std::memcpy(&reply, buf, sizeof(reply));
    assert(reply.bFrameIndex == 2 && reply.dwMaxVideoFrameSize == 640 * 360 * 2);

    control.bFrameIndex = 1;
    std::memcpy(buf, &control, sizeof(control));
    const UsbSetupPacket commit{0x21, 1, 0x0200, 1, 26};
    assert(dev.handle_ep0(commit, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok);
    assert(fx.commit_changed && fx.committed_frame_index == 1 && dev.committed);

    const UsbSetupPacket invalid{0xa1, 0x81, 0x3f00, 0x0200, 2};
    assert(dev.handle_ep0(invalid, buf, sizeof(buf), out_len, fx) == Ep0Result::Stall);
    assert(dev.last_error_code != 0);
}

} // namespace

int main() {
    test_dw_i2c_framing();
    const auto layout = test_sensor_probe_and_imx219();
    test_dphy_and_csi2(layout);
    test_capture_buffers();
    test_usb_records();
    return 0;
}
