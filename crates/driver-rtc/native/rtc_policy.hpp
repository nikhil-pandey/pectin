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

// send copies exactly eight words through the locked DMA transport. Both
// callbacks borrow the local frame synchronously and must not retain it.
enum class Reply : uint8_t { unavailable = 0, failed = 1, received = 2 };
struct Mailbox {
    Reply (*send)(uint32_t *frame) noexcept;
    void (*failure)(bool write, uint32_t reg, uint32_t value, bool call_ok, const uint32_t *frame) noexcept;
};

enum class Change : uint8_t { invalid = 0, deferred = 1, stored = 2, failed = 3 };
struct WriteLimiter;

extern "C" {
uint32_t pectin_rtc_epoch(uint64_t seconds, uint32_t ns) noexcept;
int64_t pectin_rtc_from_calendar(uint64_t seconds, uint32_t ns, uint64_t monotonic) noexcept;
bool pectin_rtc_to_calendar(int64_t offset, uint64_t monotonic, uint64_t *seconds, uint32_t *ns) noexcept;
uint32_t pectin_rtc_uv_to_mv(uint32_t uv) noexcept;
bool pectin_rtc_present(BatteryTelemetry) noexcept;
size_t pectin_rtc_summary(BatteryTelemetry, char *buf, size_t cap) noexcept;
Sample pectin_rtc_sample(Mailbox) noexcept;
void pectin_rtc_inspect(Mailbox, Snapshot *) noexcept;
bool pectin_rtc_charge(Mailbox, uint32_t uv) noexcept;
uint32_t pectin_rtc_start(Mailbox, Sample) noexcept;
bool pectin_rtc_save_start(Mailbox, int64_t offset) noexcept;
Change pectin_rtc_update(Mailbox, WriteLimiter *, uint64_t seconds, uint32_t ns, uint64_t now,
                         uint32_t *written) noexcept;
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
};

template<const Mailbox &mailbox>
class MailboxClock {
    WriteLimiter history{};

public:
    static Sample sample() noexcept { return pectin_rtc_sample(mailbox); }
    static Snapshot inspect() noexcept {
        Snapshot state{};
        pectin_rtc_inspect(mailbox, &state);
        return state;
    }
    static bool charge(uint32_t uv) noexcept { return pectin_rtc_charge(mailbox, uv); }
    static uint32_t start(Sample time) noexcept { return pectin_rtc_start(mailbox, time); }
    static bool save_start(int64_t offset) noexcept { return pectin_rtc_save_start(mailbox, offset); }

    // The service holds the clock lock and initializes written before the call.
    Change update(uint64_t seconds, uint32_t ns, uint64_t now, uint32_t &written) noexcept {
        return pectin_rtc_update(mailbox, &history, seconds, ns, now, &written);
    }
};

static_assert(kMboxRtcWords * sizeof(uint32_t) == 32 && alignof(uint32_t) == 4);
static_assert(sizeof(Mailbox) == 16 && alignof(Mailbox) == 8 && offsetof(Mailbox, failure) == 8);
static_assert(sizeof(Sample) == 8 && alignof(Sample) == 4 && offsetof(Sample, readable) == 4);
static_assert(sizeof(BatteryTelemetry) == 20 && alignof(BatteryTelemetry) == 4);
static_assert(offsetof(BatteryTelemetry, bbat_uv) == 4 && offsetof(BatteryTelemetry, chg_max_uv) == 16);
static_assert(sizeof(Snapshot) == 36 && alignof(Snapshot) == 4);
static_assert(offsetof(Snapshot, battery) == 8 && offsetof(Snapshot, alarm_known) == 28 && offsetof(Snapshot, alarm) == 32);
static_assert(sizeof(WriteLimiter) == 16 && alignof(WriteLimiter) == 8);
static_assert(offsetof(WriteLimiter, last_epoch) == 4 && offsetof(WriteLimiter, last_write_us) == 8);
static_assert(sizeof(Reply) == 1 && sizeof(Change) == 1);

bool register_rtc() noexcept;

} // namespace pectin::rtc
