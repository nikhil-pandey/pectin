#pragma once
/* Raspberry Pi 5 RP1 camera registers, port wiring, sensors and mode tables.
 * The Rust camera driver owns the controller sequences and image processing.
 *
 * All register offsets, pinmux funcsel indices, clock offsets, I2C addresses,
 * chip IDs, and D-PHY / CSI-2 bitfields verified against official raspberrypi/linux:
 *   - arch/arm64/boot/dts/broadcom/rp1.dtsi & bcm2712-rpi-5-b.dts
 *   - drivers/pinctrl/pinctrl-rp1.c
 *   - drivers/clk/clk-rp1.c
 *   - drivers/i2c/busses/i2c-designware-core.h
 *   - drivers/media/platform/raspberrypi/rp1-cfe/{dphy.c,csi2.c,cfe.c}
 *   - drivers/media/i2c/{imx219.c,ov5647.c,imx708.c,imx477.c,imx296.c}
 */

#include <stddef.h>
#include <stdint.h>

namespace pectin::cam {

/* =========================================================================
 * 1. RP1 Southbridge Peripheral Offsets (relative to RP1 BAR1 @ 0x1f00000000)
 * ========================================================================= */
inline constexpr uint32_t kNumCamPorts = 2u;

/* RP1 Clocks (rp1.dtsi: clocks_main @ 0x40018000 -> BAR1 + 0x18000) */
inline constexpr uint64_t kRp1ClocksOffset      = 0x018000ULL;
inline constexpr uint32_t kClkMipi0CfgCtrl      = 0x000c4u;
inline constexpr uint32_t kClkMipi0CfgDivInt    = 0x000c8u;
inline constexpr uint32_t kClkMipi0CfgSel       = 0x000d0u;
inline constexpr uint32_t kClkMipi1CfgCtrl      = 0x000d4u;
inline constexpr uint32_t kClkMipi1CfgDivInt    = 0x000d8u;
inline constexpr uint32_t kClkMipi1CfgSel       = 0x000e0u;
inline constexpr uint32_t kClkCtrlEnable        = 1u << 11;
inline constexpr uint32_t kClkCtrlAuxSrcShift   = 5u;
inline constexpr uint32_t kClkCtrlAuxSrcMask    = 0x1Fu << kClkCtrlAuxSrcShift;
inline constexpr uint32_t kRp1ClkSysHz          = 200000000u; /* rp1.dtsi clk_sys = 200 MHz */

/* RP1 Bank 2 GPIO / SYS_RIO / PADS (GPIO 34..53, verified from pinctrl-rp1.c & fan_rp1.cpp) */
inline constexpr uint64_t kRp1IoBank2Offset     = 0x0d8000ULL;
inline constexpr uint64_t kRp1SysRio2Offset     = 0x0e8000ULL;
inline constexpr uint64_t kRp1PadsBank2Offset   = 0x0f8000ULL;
inline constexpr uint32_t kRp1Bank2FirstGpio    = 34u;
inline constexpr uint32_t kRp1Bank2GpioCount    = 20u; /* GPIO 34..53 */

inline constexpr uint32_t kGpioCtrlFuncselMask  = 0x1Fu;
inline constexpr uint32_t kFuncselI2cBank2      = 3u; /* PIN(38..41): a3 = i2c6 / i2c4 */
inline constexpr uint32_t kFuncselSysRio        = 5u; /* a5 = SYS_RIO (GPIO) */

inline constexpr uint32_t kRioOut               = 0x00u;
inline constexpr uint32_t kRioOe                = 0x04u;
inline constexpr uint32_t kRioSetAlias          = 0x2000u;
inline constexpr uint32_t kRioClrAlias          = 0x3000u;

/* RP1 Pads Bank 2 register bits (rp1-peripherals / pinctrl-rp1.c) */
inline constexpr uint32_t kPadOutDisable        = 1u << 7;
inline constexpr uint32_t kPadInputEnable       = 1u << 6;
inline constexpr uint32_t kPadDriveMask         = 3u << 4;
inline constexpr uint32_t kPadDrive4mA          = 1u << 4;
inline constexpr uint32_t kPadPullUpEnable      = 1u << 3;
inline constexpr uint32_t kPadPullDownEnable    = 1u << 2;
inline constexpr uint32_t kPadSchmittEnable     = 1u << 1;

inline constexpr uint32_t bank2_gpio_ctrl_off(uint32_t gpio) noexcept {
    return (gpio - kRp1Bank2FirstGpio) * 8u + 4u;
}
inline constexpr uint32_t bank2_pad_off(uint32_t gpio) noexcept {
    return 0x04u + (gpio - kRp1Bank2FirstGpio) * 4u;
}
inline constexpr uint32_t bank2_rio_bit(uint32_t gpio) noexcept {
    return 1u << (gpio - kRp1Bank2FirstGpio);
}

/* Dual-port Pi 5 CAM0 & CAM1 hardware configuration (rp1.dtsi + bcm2712-rpi-5-b.dts) */
struct CamPortConfig {
    uint32_t port_index;
    const char *name;
    uint32_t power_gpio;       /* cam0_reg=GPIO34, cam1_reg=GPIO46 (enable-active-high) */
    uint32_t i2c_sda_gpio;     /* CAM0=GPIO38 (i2c6), CAM1=GPIO40 (i2c4) */
    uint32_t i2c_scl_gpio;     /* CAM0=GPIO39 (i2c6), CAM1=GPIO41 (i2c4) */
    uint32_t i2c_funcsel;      /* 3 (a3) */
    uint64_t i2c_offset;       /* rp1_i2c6=0x088000, rp1_i2c4=0x080000 */
    uint64_t csi2_offset;      /* rp1_csi0=0x110000, rp1_csi1=0x128000 */
    uint64_t dphy_offset;      /* rp1_csi0=0x114000, rp1_csi1=0x12c000 */
    uint64_t mipicfg_offset;   /* rp1_csi0=0x120000, rp1_csi1=0x138000 */
    uint64_t pisp_fe_offset;   /* rp1_csi0=0x124000, rp1_csi1=0x13c000 */
    uint32_t clk_ctrl_off;     /* CLK_MIPI0_CFG_CTRL / CLK_MIPI1_CFG_CTRL */
    uint32_t clk_div_int_off;  /* CLK_MIPI0_CFG_DIV_INT / CLK_MIPI1_CFG_DIV_INT */
    uint32_t clk_sel_off;      /* CLK_MIPI0_CFG_SEL / CLK_MIPI1_CFG_SEL */
    uint32_t rp1_irq;          /* 47 (CSI0), 48 (CSI1) */
};

inline constexpr CamPortConfig kCamPorts[kNumCamPorts] = {
    {
        0u, "CAM0",
        34u, 38u, 39u, kFuncselI2cBank2,
        0x088000ULL, /* rp1_i2c6 (i2c_csi_dsi0) */
        0x110000ULL, /* rp1_csi0 CSI2 DMA */
        0x114000ULL, /* rp1_csi0 DW D-PHY / CSI Host */
        0x120000ULL, /* rp1_csi0 MIPICFG */
        0x124000ULL, /* rp1_csi0 PiSP FE */
        kClkMipi0CfgCtrl, kClkMipi0CfgDivInt, kClkMipi0CfgSel,
        47u,
    },
    {
        1u, "CAM1",
        46u, 40u, 41u, kFuncselI2cBank2,
        0x080000ULL, /* rp1_i2c4 (i2c_csi_dsi1) */
        0x128000ULL, /* rp1_csi1 CSI2 DMA */
        0x12c000ULL, /* rp1_csi1 DW D-PHY / CSI Host */
        0x138000ULL, /* rp1_csi1 MIPICFG */
        0x13c000ULL, /* rp1_csi1 PiSP FE */
        kClkMipi1CfgCtrl, kClkMipi1CfgDivInt, kClkMipi1CfgSel,
        48u,
    },
};

/* =========================================================================
 * 2. Synopsys DesignWare I2C Master (drivers/i2c/busses/i2c-designware-core.h)
 * ========================================================================= */
enum class I2cStatus : uint32_t {
    Ok = 0,
    BusNotReady = 1,
    InvalidArg = 2,
    TxAbort = 3,
    Timeout = 4,
};

/* =========================================================================
 * 3. RP1 Synopsys DesignWare MIPI D-PHY (rp1-cfe/dphy.c)
 * ========================================================================= */
inline constexpr uint32_t kDphyVersion          = 0x000u;
inline constexpr uint32_t kDphyResetN           = 0x008u;
inline constexpr uint32_t kDphyPhyShutdownZ     = 0x040u;
inline constexpr uint32_t kDphyDphyRstZ         = 0x044u;
inline constexpr uint32_t kDphyPhyRx            = 0x048u;
inline constexpr uint32_t kDphyPhyStopState     = 0x04cu;
inline constexpr uint32_t kDphyPhyTstCtrl0      = 0x050u;
inline constexpr uint32_t kDphyPhyTstCtrl1      = 0x054u;

inline constexpr uint32_t kDphyTstCtrl0Clk      = 1u << 1;
inline constexpr uint32_t kDphyTstCtrl1TestEn   = 1u << 16;

/* D-PHY internal test-bus register addresses */
inline constexpr uint8_t kDphyTestRegHsRxLane0  = 0x44u; /* hsfreqrange << 1 */

/* =========================================================================
 * 4. RP1 MIPICFG & CSI-2 DMA Receiver (rp1-cfe/cfe.c & rp1-cfe/csi2.c)
 * ========================================================================= */
/* MIPICFG registers */
inline constexpr uint32_t kMipiCfgCfg           = 0x004u;
inline constexpr uint32_t kMipiCfgInts          = 0x034u;
inline constexpr uint32_t kMipiCfgSelCsi        = 1u << 0;

/* CSI-2 global registers (verified against drivers/media/platform/raspberrypi/rp1-cfe/csi2.c) */
inline constexpr uint32_t kCsi2Status           = 0x000u;
inline constexpr uint32_t kCsi2DiscardsOverflow = 0x008u;
inline constexpr uint32_t kCsi2DiscardsInactive = 0x00cu;
inline constexpr uint32_t kCsi2DiscardsUnmatch  = 0x010u; /* [31:24]=last unmatched VC/DT, [23:0]=count */
inline constexpr uint32_t kCsi2DiscardsLenLim   = 0x014u;

/* CSI-2 per-channel registers (ch = 0..3, stride 0x40) */
inline constexpr uint32_t csi2_ch_ctrl(uint32_t ch) noexcept       { return ch * 0x40u + 0x28u; }
inline constexpr uint32_t csi2_ch_addr0(uint32_t ch) noexcept      { return ch * 0x40u + 0x2cu; }
inline constexpr uint32_t csi2_ch_stride(uint32_t ch) noexcept     { return ch * 0x40u + 0x30u; }
inline constexpr uint32_t csi2_ch_length(uint32_t ch) noexcept     { return ch * 0x40u + 0x34u; }
inline constexpr uint32_t csi2_ch_debug(uint32_t ch) noexcept      { return ch * 0x40u + 0x38u; }
inline constexpr uint32_t csi2_ch_addr1(uint32_t ch) noexcept      { return ch * 0x40u + 0x3cu; }
inline constexpr uint32_t csi2_ch_frame_size(uint32_t ch) noexcept { return ch * 0x40u + 0x40u; }
inline constexpr uint32_t csi2_ch_comp_ctrl(uint32_t ch) noexcept  { return ch * 0x40u + 0x44u; }

/* MIPI CSI-2 Data Types */
inline constexpr uint8_t kMipiDtRaw10 = 0x2Bu;
inline constexpr uint8_t kMipiDtRaw12 = 0x2Cu;

/* =========================================================================
 * 5. Multi-Sensor Auto-Probe Table (All 5 Official Raspberry Pi Cameras)
 * ========================================================================= */
enum class SensorId : uint32_t {
    None   = 0,
    Imx219 = 1, /* Pi Camera Module v2 / v2.1 (8 MP) */
    Ov5647 = 2, /* Pi Camera Module v1 / v1.3 (5 MP) */
    Imx708 = 3, /* Pi Camera Module 3 (12 MP + DW9807 AF VCM) */
    Imx477 = 4, /* Pi High Quality Camera (12.3 MP) */
    Imx296 = 5, /* Pi Global Shutter Camera (1.6 MP) */
};

enum class SensorReadOrder : uint8_t {
    BigEndian16 = 0,
    LittleEndian16 = 1,
};

struct CamModeSpec {
    const char *name;
    uint16_t width;
    uint16_t height;
    uint16_t fps;
    uint16_t crop_left;      /* sensor array offset from active area */
    uint16_t crop_top;
    uint16_t crop_width;
    uint16_t crop_height;
    uint8_t bin_h;           /* IMX219: 0=none, 1=2x2, 3=2x2 analog */
    uint8_t bin_v;
    uint16_t line_length_pck;
    uint16_t vts_default;
    uint8_t mipi_dt;         /* 0x2b = RAW10, 0x2c = RAW12 */
    uint8_t bpp;             /* 10 or 12 */
};

struct SensorProbeEntry {
    SensorId id;
    const char *name;
    const char *model_label;
    uint8_t i2c_addr;
    uint16_t chip_id_reg;
    SensorReadOrder id_order;
    uint16_t id_mask;
    uint16_t id_shift;
    uint16_t expected_id;
    uint8_t vcm_i2c_addr;    /* 0x0c for DW9807 on IMX708, 0 otherwise */
    uint8_t mipi_lanes;
    uint32_t link_freq_mhz;
    uint8_t default_dt;
    bool full_mode_init_ready;
};

inline constexpr SensorProbeEntry kSensorProbeTable[] = {
    {
        SensorId::Imx219, "imx219", "Raspberry Pi Camera Module v2 (IMX219)",
        0x10u, 0x0000u, SensorReadOrder::BigEndian16, 0xFFFFu, 0u, 0x0219u,
        0x00u, 2u, 456u, kMipiDtRaw10, true,
    },
    {
        SensorId::Ov5647, "ov5647", "Raspberry Pi Camera Module v1 (OV5647)",
        0x36u, 0x300Au, SensorReadOrder::BigEndian16, 0xFFFFu, 0u, 0x5647u,
        0x00u, 2u, 280u, kMipiDtRaw10, false, /* probe + stream/ctrl verified; mode PLL table staged */
    },
    {
        SensorId::Imx708, "imx708", "Raspberry Pi Camera Module 3 (IMX708)",
        0x1Au, 0x0016u, SensorReadOrder::BigEndian16, 0xFFFFu, 0u, 0x0708u,
        0x0Cu /* DW9807 VCM */, 2u, 450u, kMipiDtRaw10, false, /* probe + VCM verified */
    },
    {
        SensorId::Imx477, "imx477", "Raspberry Pi HQ Camera (IMX477)",
        0x1Au, 0x0016u, SensorReadOrder::BigEndian16, 0xFFFFu, 0u, 0x0477u,
        0x00u, 2u, 450u, kMipiDtRaw12, false, /* probe verified */
    },
    {
        SensorId::Imx296, "imx296", "Raspberry Pi Global Shutter Camera (IMX296)",
        0x1Au, 0x3148u, SensorReadOrder::LittleEndian16, 0x01FFu, 6u, 296u,
        0x00u, 1u, 594u, kMipiDtRaw10, false, /* probe verified (BIT(15) = mono flag) */
    },
};

/* =========================================================================
 * 6. Sony IMX219 Register Map and Mode Tables (imx219.c)
 * ========================================================================= */
inline constexpr uint16_t kImx219RegModeSelect   = 0x0100u; /* 0=standby, 1=stream */
inline constexpr uint16_t kImx219RegCsiLaneMode  = 0x0114u; /* 0x01=2-lane, 0x03=4-lane */
inline constexpr uint16_t kImx219RegExckFreq     = 0x012au; /* 16-bit: (MHz << 8) */
inline constexpr uint16_t kImx219RegDigitalGain  = 0x0158u; /* 16-bit: 0x0100 = 1.0x */
inline constexpr uint16_t kImx219RegBinningH     = 0x0174u;
inline constexpr uint16_t kImx219RegBinningV     = 0x0175u;
inline constexpr uint16_t kImx219RegPllVtMpy     = 0x0306u; /* 16-bit */
inline constexpr uint16_t kImx219RegOppxckDiv    = 0x0309u;
inline constexpr uint16_t kImx219RegPllOpMpy     = 0x030cu; /* 16-bit */

inline constexpr uint16_t kImx219LineLength      = 3448u; /* Verified from imx219.c */

/* IMX219 modes:
 *   Mode 0: 1640x1232 @ 30 fps (2x2 binned full 3280x2464 sensor FoV; VTS = 1763 -> 30.00 fps)
 *   Mode 1: 1280x720  @ 30 fps (2x2 binned centered 2560x1440 window; VTS = 1763 -> 30.00 fps)
 * Note: 182,400,000 / (3448 * 1763) = 30.0057 fps!
 */
inline constexpr CamModeSpec kImx219Modes[2] = {
    {
        "1640x1232@30 (2x2 full-FoV)",
        1640u, 1232u, 30u,
        0u, 0u, 3280u, 2464u,
        1u, 1u, kImx219LineLength, 1763u,
        kMipiDtRaw10, 10u,
    },
    {
        "1280x720@30 (2x2 16:9)",
        1280u, 720u, 30u,
        360u, 512u, 2560u, 1440u,
        1u, 1u, kImx219LineLength, 1763u,
        kMipiDtRaw10, 10u,
    },
};

/* Auto-probe result for a camera port */
struct SensorProbeResult {
    SensorId id = SensorId::None;
    const SensorProbeEntry *entry = nullptr;
    uint16_t raw_id_reg = 0u;
    bool mono = false;         /* IMX296LL monochrome bit */
    bool vcm_present = false;  /* DW9807 VCM detected at 0x0c (IMX708) */
};

}  // namespace pectin::cam

#include "../../crates/driver-camera/native/rp1.hpp"
