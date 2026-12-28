#pragma once

// Included by cam_rp1_regs.hpp after the native register and sensor tables.
namespace pectin::cam {

struct CameraBus {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    void (*delay)(uint32_t) noexcept;
};

template <class Bus>
CameraBus camera_bus(Bus &bus, void (*delay)(uint32_t) noexcept = [](uint32_t) noexcept {}) noexcept {
    return {
        &bus,
        [](void *context, uint32_t reg) noexcept { return static_cast<Bus *>(context)->rd32(reg); },
        [](void *context, uint32_t reg, uint32_t value) noexcept {
            static_cast<Bus *>(context)->wr32(reg, value);
        },
        delay,
    };
}

struct CameraMaster {
    CameraBus bus;
    DwI2cSclTiming standard, fast;
    uint32_t last_abort = 0;
    uint8_t address = 0xff;
    bool fast_mode = false;
};

struct CameraProbe {
    SensorId id;
    uint16_t raw;
    bool mono, vcm;
};

struct CameraMode {
    uint16_t width, height, left, top, crop_width, crop_height, line_length, vts;
    uint8_t bin_h, bin_v, bpp;
};

static_assert(sizeof(CameraBus) == 32 && alignof(CameraBus) == 8);
static_assert(offsetof(CameraBus, context) == 0 && offsetof(CameraBus, read) == 8);
static_assert(offsetof(CameraBus, write) == 16 && offsetof(CameraBus, delay) == 24);
static_assert(sizeof(DwI2cSclTiming) == 16 && alignof(DwI2cSclTiming) == 4);
static_assert(offsetof(DwI2cSclTiming, hcnt) == 0 && offsetof(DwI2cSclTiming, lcnt) == 4);
static_assert(offsetof(DwI2cSclTiming, spklen) == 8 && offsetof(DwI2cSclTiming, sda_hold) == 12);
static_assert(sizeof(CameraMaster) == 72 && alignof(CameraMaster) == 8);
static_assert(offsetof(CameraMaster, bus) == 0 && offsetof(CameraMaster, standard) == 32);
static_assert(offsetof(CameraMaster, fast) == 48 && offsetof(CameraMaster, last_abort) == 64);
static_assert(offsetof(CameraMaster, address) == 68 && offsetof(CameraMaster, fast_mode) == 69);
static_assert(sizeof(CameraProbe) == 8 && alignof(CameraProbe) == 4);
static_assert(offsetof(CameraProbe, id) == 0 && offsetof(CameraProbe, raw) == 4);
static_assert(offsetof(CameraProbe, mono) == 6 && offsetof(CameraProbe, vcm) == 7);
static_assert(sizeof(CameraMode) == 20 && alignof(CameraMode) == 2);
static_assert(offsetof(CameraMode, width) == 0 && offsetof(CameraMode, height) == 2);
static_assert(offsetof(CameraMode, left) == 4 && offsetof(CameraMode, top) == 6);
static_assert(offsetof(CameraMode, crop_width) == 8 && offsetof(CameraMode, crop_height) == 10);
static_assert(offsetof(CameraMode, line_length) == 12 && offsetof(CameraMode, vts) == 14);
static_assert(offsetof(CameraMode, bin_h) == 16 && offsetof(CameraMode, bin_v) == 17);
static_assert(offsetof(CameraMode, bpp) == 18);
static_assert(sizeof(SensorProbeEntry) == 48 && alignof(SensorProbeEntry) == 8);
static_assert(offsetof(SensorProbeEntry, id) == 0 && offsetof(SensorProbeEntry, name) == 8);
static_assert(offsetof(SensorProbeEntry, model_label) == 16 && offsetof(SensorProbeEntry, i2c_addr) == 24);
static_assert(offsetof(SensorProbeEntry, chip_id_reg) == 26 && offsetof(SensorProbeEntry, id_order) == 28);
static_assert(offsetof(SensorProbeEntry, id_mask) == 30 && offsetof(SensorProbeEntry, id_shift) == 32);
static_assert(offsetof(SensorProbeEntry, expected_id) == 34 && offsetof(SensorProbeEntry, vcm_i2c_addr) == 36);
static_assert(offsetof(SensorProbeEntry, mipi_lanes) == 37 && offsetof(SensorProbeEntry, link_freq_mhz) == 40);
static_assert(offsetof(SensorProbeEntry, default_dt) == 44 && offsetof(SensorProbeEntry, full_mode_init_ready) == 45);
static_assert(sizeof(kSensorProbeTable) == 5 * sizeof(SensorProbeEntry));

extern "C" {
bool pectin_camera_i2c_init(CameraMaster *, bool) noexcept;
I2cStatus pectin_camera_i2c_transfer(CameraMaster *, uint8_t, const uint8_t *, size_t, uint8_t *, size_t) noexcept;
CameraProbe pectin_camera_probe(CameraMaster *, const SensorProbeEntry *) noexcept;
I2cStatus pectin_camera_standby(void *, I2cStatus (*)(void *, uint16_t, uint8_t) noexcept) noexcept;
I2cStatus pectin_camera_configure(CameraMaster *, const CameraMode *, bool) noexcept;
I2cStatus pectin_camera_stream(CameraMaster *, SensorId, bool) noexcept;
I2cStatus pectin_camera_exposure(CameraMaster *, SensorId, uint32_t, uint16_t) noexcept;
I2cStatus pectin_camera_gain(CameraMaster *, SensorId, uint32_t) noexcept;
uint16_t pectin_camera_clamp_exposure(uint32_t, uint16_t) noexcept;
uint8_t pectin_camera_gain_register(uint32_t) noexcept;
uint32_t pectin_camera_register_gain(uint8_t) noexcept;
uint32_t pectin_camera_stride(uint32_t, uint8_t) noexcept;
bool pectin_camera_dphy_range(uint32_t, uint8_t *) noexcept;
bool pectin_camera_dphy_start(const CameraBus *, uint32_t, uint32_t, uint8_t *) noexcept;
void pectin_camera_dphy_stop(const CameraBus *) noexcept;
void pectin_camera_csi_buffer(const CameraBus *, uint32_t, uint64_t, uint32_t, uint32_t) noexcept;
void pectin_camera_csi_stop(const CameraBus *, uint32_t) noexcept;
uint32_t pectin_camera_csi_arm(const CameraBus *, uint32_t, uint8_t, uint32_t, uint32_t,
                             uint64_t, uint32_t, uint32_t) noexcept;
uint32_t pectin_camera_bt601(uint8_t, uint8_t, uint8_t) noexcept;
bool pectin_camera_half_yuy2(const uint8_t *, uint32_t, uint32_t, uint32_t, uint8_t *, uint32_t) noexcept;
bool pectin_camera_nv12(const uint8_t *, uint32_t, uint32_t, uint32_t, uint8_t *, uint32_t,
                        uint8_t *, uint32_t) noexcept;
}

// The state is call-local to the native lock holder. Each operation borrows
// the MMIO mapping and the delay callback synchronously.
template <class Bus, class Delay>
struct DwI2cMaster {
    CameraMaster master;

    DwI2cMaster(Bus &bus, Delay delay, uint32_t clock = kRp1ClkSysHz) noexcept
        : master{camera_bus(bus, delay), compute_dw_i2c_timing(clock, false),
                 compute_dw_i2c_timing(clock, true)} {}

    bool init(bool fast = false) noexcept { return pectin_camera_i2c_init(&master, fast); }
    uint32_t last_abort_source() const noexcept { return master.last_abort; }

    I2cStatus xfer(uint8_t addr, const uint8_t *tx, size_t writes, uint8_t *rx, size_t reads) noexcept {
        return pectin_camera_i2c_transfer(&master, addr, tx, writes, rx, reads);
    }

    // The host workload also exercises individual transactions outside a sensor sequence.
    I2cStatus write_reg16_u8(uint8_t addr, uint16_t reg, uint8_t value) noexcept {
        const uint8_t bytes[] = {uint8_t(reg >> 8), uint8_t(reg), value};
        return xfer(addr, bytes, sizeof(bytes), nullptr, 0);
    }
    I2cStatus write_reg16_u16be(uint8_t addr, uint16_t reg, uint16_t value) noexcept {
        const uint8_t bytes[] = {uint8_t(reg >> 8), uint8_t(reg), uint8_t(value >> 8), uint8_t(value)};
        return xfer(addr, bytes, sizeof(bytes), nullptr, 0);
    }
    I2cStatus read_reg16_u8(uint8_t addr, uint16_t reg, uint8_t &out) noexcept {
        const uint8_t bytes[] = {uint8_t(reg >> 8), uint8_t(reg)};
        return xfer(addr, bytes, sizeof(bytes), &out, 1);
    }
    I2cStatus read_reg16_u16be(uint8_t addr, uint16_t reg, uint16_t &out) noexcept {
        const uint8_t bytes[] = {uint8_t(reg >> 8), uint8_t(reg)};
        uint8_t reply[2]{};
        const auto status = xfer(addr, bytes, sizeof(bytes), reply, 2);
        if (status == I2cStatus::Ok) out = uint16_t(reply[0] << 8 | reply[1]);
        return status;
    }
    I2cStatus read_reg16_u16le(uint8_t addr, uint16_t reg, uint16_t &out) noexcept {
        const auto status = read_reg16_u16be(addr, reg, out);
        if (status == I2cStatus::Ok) out = __builtin_bswap16(out);
        return status;
    }
    I2cStatus write_reg8_u8(uint8_t addr, uint8_t reg, uint8_t value) noexcept {
        const uint8_t bytes[] = {reg, value};
        return xfer(addr, bytes, sizeof(bytes), nullptr, 0);
    }
    I2cStatus read_reg8_u8(uint8_t addr, uint8_t reg, uint8_t &out) noexcept {
        return xfer(addr, &reg, 1, &out, 1);
    }
};

template <class Master>
bool probe_known_sensors(Master &i2c, SensorProbeResult &out) noexcept {
    const auto result = pectin_camera_probe(&i2c.master, kSensorProbeTable);
    out = {};
    for (const auto &sensor : kSensorProbeTable) {
        if (result.id == sensor.id) {
            out = {result.id, &sensor, result.raw, result.mono, result.vcm};
            return true;
        }
    }
    return false;
}

template <class Sensor>
I2cStatus imx219_standby(Sensor &sensor) noexcept {
    return pectin_camera_standby(&sensor, [](void *context, uint16_t reg, uint8_t value) noexcept {
        return static_cast<Sensor *>(context)->write_reg16_u8(kImx219I2cAddr, reg, value);
    });
}

template <class Master>
I2cStatus imx219_configure_mode(Master &i2c, const CamModeSpec &m, bool bars = false) noexcept {
    const CameraMode mode{m.width, m.height, m.crop_left, m.crop_top, m.crop_width, m.crop_height,
                          m.line_length_pck, m.vts_default, m.bin_h, m.bin_v, m.bpp};
    return pectin_camera_configure(&i2c.master, &mode, bars);
}

inline uint16_t imx219_clamp_exposure(uint32_t lines, uint16_t vts) noexcept {
    return pectin_camera_clamp_exposure(lines, vts);
}
inline uint8_t imx219_gain_x256_to_reg(uint32_t gain) noexcept { return pectin_camera_gain_register(gain); }
inline uint32_t imx219_reg_to_gain_x256(uint8_t reg) noexcept { return pectin_camera_register_gain(reg); }
inline uint32_t compute_csi_packed_stride(uint32_t width, uint8_t bpp) noexcept {
    return pectin_camera_stride(width, bpp);
}
inline bool dphy_lookup_hsfreqrange(uint32_t mbps, uint8_t &code) noexcept {
    return pectin_camera_dphy_range(mbps, &code);
}

template <class Bus, class Delay>
bool dphy_start_rx(Bus &bus, Delay delay, uint32_t lanes, uint32_t mhz, uint8_t &code) noexcept {
    const auto io = camera_bus(bus, delay);
    return pectin_camera_dphy_start(&io, lanes, mhz, &code);
}

template <class Bus>
void dphy_stop_rx(Bus &bus) noexcept {
    const auto io = camera_bus(bus);
    pectin_camera_dphy_stop(&io);
}

template <class Bus>
void csi2_program_dma_buffer(Bus &bus, uint32_t channel, uint64_t address,
                             uint32_t stride, uint32_t size) noexcept {
    const auto io = camera_bus(bus);
    pectin_camera_csi_buffer(&io, channel, address, stride, size);
}

template <class Bus>
void csi2_stop_channel(Bus &bus, uint32_t channel) noexcept {
    const auto io = camera_bus(bus);
    pectin_camera_csi_stop(&io, channel);
}

template <class Bus>
uint32_t csi2_start_channel_and_arm(Bus &bus, uint32_t channel, uint8_t type, uint32_t width,
                                    uint32_t height, uint64_t address, uint32_t stride, uint32_t size) noexcept {
    const auto io = camera_bus(bus);
    return pectin_camera_csi_arm(&io, channel, type, width, height, address, stride, size);
}

inline void rgb8_to_bt601(uint8_t r, uint8_t g, uint8_t b, uint8_t &y, uint8_t &u, uint8_t &v) noexcept {
    const uint32_t yuv = pectin_camera_bt601(r, g, b);
    y = uint8_t(yuv);
    u = uint8_t(yuv >> 8);
    v = uint8_t(yuv >> 16);
}

inline bool debayer_rggb10_packed_half_to_yuy2(const uint8_t *raw, uint32_t stride, uint32_t w, uint32_t h,
                                              uint8_t *output, uint32_t pitch) noexcept {
    return pectin_camera_half_yuy2(raw, stride, w, h, output, pitch);
}

inline bool debayer_rggb10_packed_to_nv12(const uint8_t *raw, uint32_t stride, uint32_t w, uint32_t h,
                                         uint8_t *y, uint32_t y_pitch, uint8_t *uv, uint32_t uv_pitch) noexcept {
    return pectin_camera_nv12(raw, stride, w, h, y, y_pitch, uv, uv_pitch);
}
} // namespace pectin::cam
