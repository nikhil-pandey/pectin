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
struct CameraReceiver {
    CameraBus mipi, phy, csi;
};
struct CameraSetup {
    CameraTarget first;
    uint32_t lanes, mhz, width, height;
    uint8_t packet_type;
};
struct CameraArmed {
    uint64_t dma;
    uint32_t control;
    bool ready;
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
static_assert(sizeof(CameraReceiver) == 96 && alignof(CameraReceiver) == 8);
static_assert(offsetof(CameraReceiver, mipi) == 0 && offsetof(CameraReceiver, phy) == 32);
static_assert(offsetof(CameraReceiver, csi) == 64);
static_assert(sizeof(CameraSetup) == 40 && alignof(CameraSetup) == 8);
static_assert(offsetof(CameraSetup, first) == 0 && offsetof(CameraSetup, lanes) == 16);
static_assert(offsetof(CameraSetup, mhz) == 20 && offsetof(CameraSetup, width) == 24);
static_assert(offsetof(CameraSetup, height) == 28 && offsetof(CameraSetup, packet_type) == 32);
static_assert(sizeof(CameraArmed) == 16 && alignof(CameraArmed) == 8);
static_assert(offsetof(CameraArmed, dma) == 0 && offsetof(CameraArmed, control) == 8);
static_assert(offsetof(CameraArmed, ready) == 12);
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
    uint32_t index;
};

struct CameraConfigured {
    uint32_t index;
    I2cStatus status;
    CameraLayout layout;
};

enum class CameraControl : uint32_t { Exposure = 0, Gain = 1 };

static_assert(static_cast<uint32_t>(SensorId::None) == 0 && static_cast<uint32_t>(SensorId::Imx219) == 1);
static_assert(static_cast<uint32_t>(SensorId::Ov5647) == 2 && static_cast<uint32_t>(SensorId::Imx708) == 3);
static_assert(static_cast<uint32_t>(SensorId::Imx477) == 4 && static_cast<uint32_t>(SensorId::Imx296) == 5);
static_assert(static_cast<uint32_t>(I2cStatus::Ok) == 0 && static_cast<uint32_t>(I2cStatus::BusNotReady) == 1);
static_assert(static_cast<uint32_t>(I2cStatus::InvalidArg) == 2 && static_cast<uint32_t>(I2cStatus::TxAbort) == 3);
static_assert(static_cast<uint32_t>(I2cStatus::Timeout) == 4);
static_assert(sizeof(CameraBus) == 32 && alignof(CameraBus) == 8);
static_assert(offsetof(CameraBus, context) == 0 && offsetof(CameraBus, read) == 8);
static_assert(offsetof(CameraBus, write) == 16 && offsetof(CameraBus, delay) == 24);
static_assert(sizeof(CameraMaster) == 48 && alignof(CameraMaster) == 8);
static_assert(offsetof(CameraMaster, bus) == 0 && offsetof(CameraMaster, clock) == 32);
static_assert(offsetof(CameraMaster, last_abort) == 36 && offsetof(CameraMaster, address) == 40);
static_assert(offsetof(CameraMaster, fast_mode) == 41);
static_assert(sizeof(CameraProbe) == 12 && alignof(CameraProbe) == 4);
static_assert(offsetof(CameraProbe, id) == 0 && offsetof(CameraProbe, raw) == 4);
static_assert(offsetof(CameraProbe, mono) == 6 && offsetof(CameraProbe, vcm) == 7);
static_assert(offsetof(CameraProbe, index) == 8);
static_assert(sizeof(CamModeSpec) == 32 && alignof(CamModeSpec) == 8);
static_assert(offsetof(CamModeSpec, name) == 0 && offsetof(CamModeSpec, width) == 8);
static_assert(offsetof(CamModeSpec, height) == 10 && offsetof(CamModeSpec, fps) == 12);
static_assert(offsetof(CamModeSpec, crop_left) == 14 && offsetof(CamModeSpec, crop_top) == 16);
static_assert(offsetof(CamModeSpec, crop_width) == 18 && offsetof(CamModeSpec, crop_height) == 20);
static_assert(offsetof(CamModeSpec, bin_h) == 22 && offsetof(CamModeSpec, bin_v) == 23);
static_assert(offsetof(CamModeSpec, line_length_pck) == 24 && offsetof(CamModeSpec, vts_default) == 26);
static_assert(offsetof(CamModeSpec, mipi_dt) == 28 && offsetof(CamModeSpec, bpp) == 29);
static_assert(sizeof(kImx219Modes) == 2 * sizeof(CamModeSpec));
static_assert(sizeof(CameraConfigured) == 16 && alignof(CameraConfigured) == 4);
static_assert(offsetof(CameraConfigured, index) == 0 && offsetof(CameraConfigured, status) == 4);
static_assert(offsetof(CameraConfigured, layout) == 8);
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
CameraProbe pectin_camera_probe(CameraMaster *, const SensorProbeEntry *, bool enter_standby) noexcept;
CameraConfigured pectin_camera_configure(CameraMaster *, SensorId, const CamModeSpec *, size_t count,
                                         uint32_t index, bool bars) noexcept;
I2cStatus pectin_camera_stream_on(CameraMaster *, SensorId) noexcept;
bool pectin_camera_control(CameraMaster *, SensorId, bool *ready, CameraControl, uint32_t value, uint16_t vts) noexcept;
CameraLayout pectin_camera_layout(uint32_t, uint32_t, uint8_t) noexcept;
CameraArmed pectin_camera_receiver_start(const CameraReceiver *, const CameraSetup *, uint8_t *) noexcept;
void pectin_camera_receiver_stop(const CameraReceiver *, uint32_t channel, bool streaming,
                                 CameraMaster * = nullptr, SensorId = SensorId::None) noexcept;
CameraAdvance pectin_camera_advance(const CameraBus *, const CameraRing *) noexcept;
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
bool probe_known_sensors(Master &i2c, SensorProbeResult &out, bool enter_standby = false) noexcept {
    const auto result = pectin_camera_probe(&i2c.master, kSensorProbeTable, enter_standby);
    out = {};
    if (result.id == SensorId::None) return false;
    out = {result.id, &kSensorProbeTable[result.index], result.raw, result.mono, result.vcm};
    return true;
}

#if __STDC_HOSTED__
template <class Master>
I2cStatus imx219_configure_mode(Master &i2c, const CamModeSpec &m, bool bars = false) noexcept {
    return pectin_camera_configure(&i2c.master, SensorId::Imx219, &m, 1, 0, bars).status;
}
#endif

} // namespace pectin::cam
