#pragma once
#include <stddef.h>

namespace pectin::smc {

enum class Action : uint32_t {
    Done, BadArgument, SocTempFlt, SocTempSp78, NvmeTempFlt, Voltage, Current, SetMode, SetTarget,
};

struct Decision {
    Action action;
    uint32_t value;
};

static_assert(sizeof(Decision) == 8 && alignof(Decision) == 4 && offsetof(Decision, value) == 4);
static_assert(sizeof(kAllKeys) / sizeof(KeyDef) == 13);
static_assert(sizeof(KeyDef) == 16 && alignof(KeyDef) == 4);
static_assert(offsetof(KeyDef, data_type) == 4 && offsetof(KeyDef, data_size) == 8);
static_assert(offsetof(KeyDef, kind) == 12 && offsetof(KeyDef, require_nvme) == 13);
static_assert(offsetof(KeyDef, require_fan) == 14);
static_assert(unsigned(KeyKind::KeyCount) == 0 && unsigned(KeyKind::SocTempFlt) == 1 &&
              unsigned(KeyKind::SocTempSp78) == 2 && unsigned(KeyKind::NvmeTempFlt) == 3 &&
              unsigned(KeyKind::VddCoreVolt) == 4 && unsigned(KeyKind::VddCoreCurr) == 5 &&
              unsigned(KeyKind::FanNum) == 6 && unsigned(KeyKind::FanActualRpm) == 7 &&
              unsigned(KeyKind::FanTargetRpm) == 8 && unsigned(KeyKind::FanMode) == 9);
static_assert(sizeof(fan::Telemetry) == 24 && alignof(fan::Telemetry) == 4);
static_assert(offsetof(fan::Telemetry, active) == 16 && offsetof(fan::Telemetry, manual) == 20);

extern "C" {
uint32_t pectin_smc_key_count(const KeyDef *, bool, const fan::Telemetry *) noexcept;
const KeyDef *pectin_smc_find_key(const KeyDef *, bool, const fan::Telemetry *, bool by_index, uint32_t) noexcept;
uint8_t pectin_smc_attributes(KeyKind, const fan::Telemetry *) noexcept;
uint32_t pectin_smc_target_rpm(const uint8_t *) noexcept;
bool pectin_smc_temperature_valid(uint32_t millic) noexcept;
int32_t pectin_smc_hid_temperature(uint32_t millic) noexcept;
}

inline uint32_t active_key_count(bool nvme, const fan::Telemetry &fan) noexcept {
    return pectin_smc_key_count(kAllKeys, nvme, &fan);
}

// The host workload compares the identity of keys returned through both queries.
inline const KeyDef *find_key_by_index(uint32_t index, bool nvme, const fan::Telemetry &fan) noexcept {
    return pectin_smc_find_key(kAllKeys, nvme, &fan, true, index);
}

inline const KeyDef *find_key_by_code(uint32_t code, bool nvme, const fan::Telemetry &fan) noexcept {
    return pectin_smc_find_key(kAllKeys, nvme, &fan, false, code);
}

inline uint8_t attributes(KeyKind kind, const fan::Telemetry &fan) noexcept {
    return pectin_smc_attributes(kind, &fan);
}

inline uint32_t target_rpm(const uint8_t *bytes) noexcept {
    return pectin_smc_target_rpm(bytes);
}

} // namespace pectin::smc
