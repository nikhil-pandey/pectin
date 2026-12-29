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
    bool accepted;
    bool valid() const noexcept { return accepted; }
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
struct WriteLimiter {
    bool has_written;
    uint32_t last_epoch;
    uint64_t last_write_us;
};

struct Calendar {
    WriteLimiter history;
    int64_t offset;
    uint32_t rejected;
    bool running, unsaved;
};

struct Origin {
    uint64_t base_usecs;
    uint32_t start;
};

struct StoreResult {
    uint32_t written;
    Change change;
    bool warn_unsaved, warn_invalid;
};

struct BatteryReport {
    size_t length;
    uint32_t battery_mv, charge_mv;
    bool present;
};

struct Operations {
    uint64_t (*monotonic)() noexcept;
    uint64_t (*now)() noexcept;
    void (*publish)(uint32_t seconds) noexcept;
};

namespace offset {
inline constexpr uint64_t kUsecPerSec = 1'000'000;
}

extern "C" {
Sample pectin_rtc_sample(Mailbox) noexcept;
void pectin_rtc_inspect(Mailbox, Snapshot *) noexcept;
bool pectin_rtc_charge(Mailbox, uint32_t uv) noexcept;
BatteryReport pectin_rtc_report(BatteryTelemetry, char *buf, size_t cap) noexcept;
// The clock lock protects the zero-initialized calendar. Callbacks must not
// read it, reenter the clock or retain any pointer after returning.
Origin pectin_rtc_begin(Mailbox, Calendar *, Sample, uint64_t current) noexcept;
StoreResult pectin_rtc_store(Mailbox, Calendar *, uint64_t seconds, uint32_t ns, const int64_t *offset,
                             Operations) noexcept;
}

template<const Mailbox &mailbox>
class MailboxClock {
    Calendar calendar{};

public:
    static Sample sample() noexcept { return pectin_rtc_sample(mailbox); }
    static Snapshot inspect() noexcept {
        Snapshot state{};
        pectin_rtc_inspect(mailbox, &state);
        return state;
    }
    static bool charge(uint32_t uv) noexcept { return pectin_rtc_charge(mailbox, uv); }
    int64_t offset() const noexcept { return calendar.offset; }
    Origin begin(Sample time, uint64_t current) noexcept {
        return pectin_rtc_begin(mailbox, &calendar, time, current);
    }
    StoreResult store(uint64_t seconds, uint32_t ns, const int64_t *offset, Operations ops) noexcept {
        return pectin_rtc_store(mailbox, &calendar, seconds, ns, offset, ops);
    }
};

static_assert(sizeof(Calendar) == 32 && alignof(Calendar) == 8);
static_assert(offsetof(Calendar, history) == 0 && offsetof(Calendar, offset) == 16);
static_assert(offsetof(Calendar, rejected) == 24 && offsetof(Calendar, running) == 28 && offsetof(Calendar, unsaved) == 29);
static_assert(sizeof(Origin) == 16 && alignof(Origin) == 8 && offsetof(Origin, start) == 8);
static_assert(sizeof(StoreResult) == 8 && alignof(StoreResult) == 4 && offsetof(StoreResult, change) == 4);
static_assert(offsetof(StoreResult, warn_unsaved) == 5 && offsetof(StoreResult, warn_invalid) == 6);
static_assert(sizeof(Operations) == 24 && alignof(Operations) == 8);
static_assert(offsetof(Operations, now) == 8 && offsetof(Operations, publish) == 16);
static_assert(sizeof(BatteryReport) == 24 && alignof(BatteryReport) == 8);
static_assert(offsetof(BatteryReport, battery_mv) == 8 && offsetof(BatteryReport, charge_mv) == 12);
static_assert(offsetof(BatteryReport, present) == 16 && offsetof(Sample, accepted) == 5);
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
