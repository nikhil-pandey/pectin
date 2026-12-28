#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::rtc {

inline constexpr uint32_t kMboxRtcWords = 8;

struct BatteryTelemetry {
    bool bbat_ok, chg_ok, chg_range_ok;
    uint32_t bbat_uv, chg_uv, chg_min_uv, chg_max_uv;
};

struct Sample {
    uint32_t raw;
    bool readable;
    bool valid() const noexcept;
    uint32_t seconds() const noexcept { return valid() ? raw : 0; }
};

struct Snapshot {
    Sample time;
    BatteryTelemetry battery;
    bool alarm_known;
    uint32_t alarm;
};

// Synchronous calls only. get must not retain the output pointer.
struct Registers {
    bool (*get)(uint32_t, uint32_t *) noexcept;
    bool (*set)(uint32_t, uint32_t) noexcept;
};

enum class Change { invalid, deferred, stored, failed };
enum class WriteDecision : uint8_t { kWrite, kRejectInvalid, kDebounced };
struct WriteLimiter;

extern "C" {
bool pectin_rtc_valid_reg(uint32_t) noexcept;
void pectin_rtc_request(bool write, uint32_t reg, uint32_t value, uint32_t *frame) noexcept;
bool pectin_rtc_response(bool write, const uint32_t *frame, uint32_t *out) noexcept;
uint32_t pectin_rtc_epoch(uint64_t seconds, uint32_t ns) noexcept;
WriteDecision pectin_rtc_evaluate(WriteLimiter, uint64_t seconds, uint32_t ns, uint64_t now, uint32_t *out) noexcept;
int64_t pectin_rtc_from_calendar(uint64_t seconds, uint32_t ns, uint64_t monotonic) noexcept;
bool pectin_rtc_to_calendar(int64_t offset, uint64_t monotonic, uint64_t *seconds, uint32_t *ns) noexcept;
uint32_t pectin_rtc_uv_to_mv(uint32_t uv) noexcept;
bool pectin_rtc_present(BatteryTelemetry) noexcept;
size_t pectin_rtc_voltage(bool readable, uint32_t uv, char *buf, size_t cap) noexcept;
size_t pectin_rtc_summary(BatteryTelemetry, char *buf, size_t cap) noexcept;
Sample pectin_rtc_sample(Registers) noexcept;
void pectin_rtc_inspect(Registers, Snapshot *) noexcept;
bool pectin_rtc_charge(Registers, uint32_t uv) noexcept;
uint32_t pectin_rtc_start(Registers, Sample) noexcept;
bool pectin_rtc_save_start(Registers, int64_t offset) noexcept;
}

inline bool is_valid_reg_id(uint32_t reg) noexcept { return pectin_rtc_valid_reg(reg); }
inline void build_get_rtc_reg_request(uint32_t reg, uint32_t *frame) noexcept {
    pectin_rtc_request(false, reg, 0, frame);
}
inline void build_set_rtc_reg_request(uint32_t reg, uint32_t value, uint32_t *frame) noexcept {
    pectin_rtc_request(true, reg, value, frame);
}
inline bool parse_get_rtc_reg_response(const uint32_t *frame, uint32_t &value) noexcept {
    return pectin_rtc_response(false, frame, &value);
}
inline bool parse_set_rtc_reg_response(const uint32_t *frame) noexcept {
    return pectin_rtc_response(true, frame, nullptr);
}

inline bool is_valid_epoch_u32(uint32_t time) noexcept { return pectin_rtc_epoch(time, 0) != 0; }
inline bool Sample::valid() const noexcept { return readable && is_valid_epoch_u32(raw); }
inline uint32_t uv_to_mv(uint32_t uv) noexcept { return pectin_rtc_uv_to_mv(uv); }
inline bool is_battery_present(const BatteryTelemetry &b) noexcept { return pectin_rtc_present(b); }
inline size_t format_battery_summary(const BatteryTelemetry &b, char *buf, size_t cap) noexcept {
    return pectin_rtc_summary(b, buf, cap);
}

namespace offset {
inline constexpr uint64_t kUsecPerSec = 1'000'000;
inline int64_t from_calendar(uint64_t seconds, uint32_t ns, uint64_t monotonic) noexcept {
    return pectin_rtc_from_calendar(seconds, ns, monotonic);
}
inline bool to_calendar(int64_t offset, uint64_t monotonic, uint64_t &seconds, uint32_t &ns) noexcept {
    return pectin_rtc_to_calendar(offset, monotonic, &seconds, &ns);
}
} // namespace offset

struct WriteLimiter {
    bool has_written;
    uint32_t last_epoch;
    uint64_t last_write_us;

    WriteDecision evaluate_utc(uint64_t seconds, uint32_t ns, uint64_t now, uint32_t &out) const noexcept {
        return pectin_rtc_evaluate(*this, seconds, ns, now, &out);
    }
    WriteDecision evaluate_gmt(int64_t seconds, uint64_t now, uint32_t &out) const noexcept {
        return evaluate_utc(static_cast<uint64_t>(seconds), 0, now, out);
    }
    void record_write(uint32_t epoch, uint64_t now) noexcept { *this = {true, epoch, now}; }
};

template<class Firmware>
class Clock {
    static constexpr uint32_t kRegTime = 0;
    WriteLimiter history{};

    static bool get(uint32_t reg, uint32_t *out) noexcept { return Firmware::get(reg, *out); }
    static bool set(uint32_t reg, uint32_t value) noexcept { return Firmware::set(reg, value); }
    static constexpr Registers registers{get, set};

public:
    static Sample sample() noexcept { return pectin_rtc_sample(registers); }
    static Snapshot inspect() noexcept {
        Snapshot state{};
        pectin_rtc_inspect(registers, &state);
        return state;
    }
    static bool charge(uint32_t uv) noexcept { return pectin_rtc_charge(registers, uv); }
    static uint32_t start(Sample time) noexcept { return pectin_rtc_start(registers, time); }
    static bool save_start(int64_t offset) noexcept { return pectin_rtc_save_start(registers, offset); }

    // The service owns the lock and commits history only after a successful write.
    Change update(uint64_t seconds, uint32_t ns, uint64_t now, uint32_t &written) noexcept {
        uint32_t epoch = 0;
        switch (history.evaluate_utc(seconds, ns, now, epoch)) {
        case WriteDecision::kRejectInvalid: return Change::invalid;
        case WriteDecision::kDebounced: return Change::deferred;
        case WriteDecision::kWrite: break;
        }
        if (!Firmware::set(kRegTime, epoch)) return Change::failed;
        history.record_write(epoch, now);
        written = epoch;
        return Change::stored;
    }
};

static_assert(kMboxRtcWords * sizeof(uint32_t) == 32 && alignof(uint32_t) == 4);
static_assert(sizeof(Registers) == 16 && alignof(Registers) == 8 && offsetof(Registers, set) == 8);
static_assert(sizeof(Sample) == 8 && alignof(Sample) == 4 && offsetof(Sample, readable) == 4);
static_assert(sizeof(BatteryTelemetry) == 20 && alignof(BatteryTelemetry) == 4);
static_assert(offsetof(BatteryTelemetry, bbat_uv) == 4 && offsetof(BatteryTelemetry, chg_max_uv) == 16);
static_assert(sizeof(Snapshot) == 36 && alignof(Snapshot) == 4);
static_assert(offsetof(Snapshot, battery) == 8 && offsetof(Snapshot, alarm_known) == 28 && offsetof(Snapshot, alarm) == 32);
static_assert(sizeof(WriteLimiter) == 16 && alignof(WriteLimiter) == 8);
static_assert(offsetof(WriteLimiter, last_epoch) == 4 && offsetof(WriteLimiter, last_write_us) == 8);
static_assert(sizeof(WriteDecision) == 1 && static_cast<uint8_t>(WriteDecision::kDebounced) == 2);

bool register_rtc() noexcept;

} // namespace pectin::rtc
