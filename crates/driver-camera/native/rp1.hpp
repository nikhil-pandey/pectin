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

struct CameraLayout {
    uint32_t stride, bytes;
};
struct CameraTarget {
    uint64_t physical;
    uint32_t stride, bytes;
};
struct CameraRing {
    const void *context;
    uint32_t (*completed_after_barrier)(const void *) noexcept;
    CameraTarget (*target)(const void *, uint32_t) noexcept;
};
struct CameraAdvance {
    uint32_t completed, next;
    bool advanced;
};

static_assert(sizeof(CameraLayout) == 8 && alignof(CameraLayout) == 4);
static_assert(offsetof(CameraLayout, stride) == 0 && offsetof(CameraLayout, bytes) == 4);
static_assert(sizeof(CameraTarget) == 16 && alignof(CameraTarget) == 8);
static_assert(offsetof(CameraTarget, physical) == 0 && offsetof(CameraTarget, stride) == 8);
static_assert(offsetof(CameraTarget, bytes) == 12);
static_assert(sizeof(CameraRing) == 24 && alignof(CameraRing) == 8);
static_assert(offsetof(CameraRing, context) == 0 && offsetof(CameraRing, completed_after_barrier) == 8);
static_assert(offsetof(CameraRing, target) == 16);
static_assert(sizeof(CameraAdvance) == 12 && alignof(CameraAdvance) == 4);
static_assert(offsetof(CameraAdvance, completed) == 0 && offsetof(CameraAdvance, next) == 4);
static_assert(offsetof(CameraAdvance, advanced) == 8);

struct CameraMaster {
    CameraBus bus;
    uint32_t clock;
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
static_assert(sizeof(CameraMaster) == 48 && alignof(CameraMaster) == 8);
static_assert(offsetof(CameraMaster, bus) == 0 && offsetof(CameraMaster, clock) == 32);
static_assert(offsetof(CameraMaster, last_abort) == 36 && offsetof(CameraMaster, address) == 40);
static_assert(offsetof(CameraMaster, fast_mode) == 41);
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
CameraProbe pectin_camera_probe(CameraMaster *, const SensorProbeEntry *) noexcept;
I2cStatus pectin_camera_configure(CameraMaster *, const CameraMode *, bool) noexcept;
I2cStatus pectin_camera_stream(CameraMaster *, SensorId, bool) noexcept;
I2cStatus pectin_camera_exposure(CameraMaster *, SensorId, uint32_t, uint16_t) noexcept;
I2cStatus pectin_camera_gain(CameraMaster *, SensorId, uint32_t) noexcept;
CameraLayout pectin_camera_layout(uint32_t, uint32_t, uint8_t) noexcept;
bool pectin_camera_dphy_start(const CameraBus *, uint32_t, uint32_t, uint8_t *) noexcept;
void pectin_camera_dphy_stop(const CameraBus *) noexcept;
CameraAdvance pectin_camera_advance(const CameraBus *, const CameraRing *) noexcept;
void pectin_camera_csi_stop(const CameraBus *, uint32_t) noexcept;
uint32_t pectin_camera_csi_arm(const CameraBus *, uint32_t, uint8_t, uint32_t, uint32_t,
                             uint64_t, uint32_t, uint32_t) noexcept;
}

// The state is call-local to the native lock holder. Each operation borrows
// the MMIO mapping and the delay callback synchronously.
template <class Bus, class Delay>
struct DwI2cMaster {
    CameraMaster master;

    DwI2cMaster(Bus &bus, Delay delay, uint32_t clock = kRp1ClkSysHz) noexcept
        : master{camera_bus(bus, delay), clock} {}

    bool init(bool fast = false) noexcept { return pectin_camera_i2c_init(&master, fast); }
    uint32_t last_abort_source() const noexcept { return master.last_abort; }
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

template <class Master>
I2cStatus imx219_configure_mode(Master &i2c, const CamModeSpec &m, bool bars = false) noexcept {
    const CameraMode mode{m.width, m.height, m.crop_left, m.crop_top, m.crop_width, m.crop_height,
                          m.line_length_pck, m.vts_default, m.bin_h, m.bin_v, m.bpp};
    return pectin_camera_configure(&i2c.master, &mode, bars);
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
} // namespace pectin::cam
