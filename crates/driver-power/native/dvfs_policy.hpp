#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::dvfs {

inline constexpr uint32_t kMaxLevels = 32;
inline constexpr uint32_t kMaxCpus = 8;
inline constexpr uint32_t kDefaultSampleMs = 100;
inline constexpr uint32_t kDefaultUpPermille = 500;
inline constexpr uint32_t kDefaultDownFactor = 50;

struct Table {
    uint32_t count;
    uint32_t hz[kMaxLevels];
};

struct Params {
    uint32_t up_permille, down_factor, target_permille;
};

struct State {
    uint32_t idx, rate_mult;
};

struct Options {
    uint32_t on, sample_ms, up_percent, down_factor, pmic_s;
    uint32_t min_hz, max_hz, current_hz;
    int32_t tick_hz;
    uint32_t cpus;
};

enum class Status : uint32_t { Enabled, Disabled, NoRange, NoTicks };

struct Startup {
    uint64_t tick_ns;
    Params params;
    State state;
    uint32_t cpus, sample_ms, pmic_s;
    Status status;
};

struct ArmReply {
    uint64_t failures;
    uint32_t consecutive, index;
    bool changed, accepted, log_failure;
};

struct V3dCheck {
    bool exact, restore, satisfied;
};

static_assert(sizeof(Options) == 40 && alignof(Options) == 4);
static_assert(offsetof(Options, on) == 0 && offsetof(Options, sample_ms) == 4);
static_assert(offsetof(Options, up_percent) == 8 && offsetof(Options, down_factor) == 12);
static_assert(offsetof(Options, pmic_s) == 16 && offsetof(Options, min_hz) == 20);
static_assert(offsetof(Options, max_hz) == 24 && offsetof(Options, current_hz) == 28);
static_assert(offsetof(Options, tick_hz) == 32 && offsetof(Options, cpus) == 36);
static_assert(sizeof(Status) == 4 && sizeof(Startup) == 48 && alignof(Startup) == 8);
static_assert(offsetof(Startup, tick_ns) == 0 && offsetof(Startup, params) == 8);
static_assert(offsetof(Startup, state) == 20 && offsetof(Startup, cpus) == 28);
static_assert(offsetof(Startup, sample_ms) == 32 && offsetof(Startup, pmic_s) == 36);
static_assert(offsetof(Startup, status) == 40);
static_assert(sizeof(ArmReply) == 24 && alignof(ArmReply) == 8);
static_assert(offsetof(ArmReply, failures) == 0 && offsetof(ArmReply, consecutive) == 8);
static_assert(offsetof(ArmReply, index) == 12 && offsetof(ArmReply, changed) == 16);
static_assert(offsetof(ArmReply, accepted) == 17 && offsetof(ArmReply, log_failure) == 18);
static_assert(sizeof(V3dCheck) == 3 && alignof(V3dCheck) == 1);
static_assert(offsetof(V3dCheck, exact) == 0 && offsetof(V3dCheck, restore) == 1);
static_assert(offsetof(V3dCheck, satisfied) == 2);

struct Load {
    uint32_t prev_idle[kMaxCpus];
    uint64_t prev_sample_ns;
    uint64_t weighted; // Sum of busiest permille * window ms since the last summary.
    uint64_t ms;
    uint32_t peak;
};

static_assert(sizeof(Table) == 132 && alignof(Table) == 4 && offsetof(Table, hz) == 4);
static_assert(sizeof(Params) == 12 && alignof(Params) == 4);
static_assert(offsetof(Params, down_factor) == 4 && offsetof(Params, target_permille) == 8);
static_assert(sizeof(State) == 8 && alignof(State) == 4 && offsetof(State, rate_mult) == 4);
static_assert(sizeof(Load) == 64 && alignof(Load) == 8);
static_assert(offsetof(Load, prev_idle) == 0 && offsetof(Load, prev_sample_ns) == 32);
static_assert(offsetof(Load, weighted) == 40 && offsetof(Load, ms) == 48 && offsetof(Load, peak) == 56);

// Local to the governor thread. A poll may request all three operations
// together. Sample the rails before publication and summarize last.
struct Schedule {
    uint64_t period_ns, next_pmic, next_publish, next_summary;
    uint32_t sleep_ms;
    bool sample_rails, publish, summarize;
};
struct Readings {
    uint64_t core_uv, core_ua;
    uint32_t arm_hz, measured_hz, milli_c;
    bool paired;
};
struct Summary {
    uint64_t average, average_tenth, core_uv, core_ua;
    uint32_t arm_mhz, measured_mhz, peak, peak_tenth, degrees, degree_tenth;
};

static_assert(sizeof(Schedule) == 40 && alignof(Schedule) == 8);
static_assert(offsetof(Schedule, period_ns) == 0 && offsetof(Schedule, next_pmic) == 8);
static_assert(offsetof(Schedule, next_publish) == 16 && offsetof(Schedule, next_summary) == 24);
static_assert(offsetof(Schedule, sleep_ms) == 32 && offsetof(Schedule, sample_rails) == 36);
static_assert(offsetof(Schedule, publish) == 37 && offsetof(Schedule, summarize) == 38);
static_assert(sizeof(Readings) == 32 && alignof(Readings) == 8);
static_assert(offsetof(Readings, core_uv) == 0 && offsetof(Readings, core_ua) == 8);
static_assert(offsetof(Readings, arm_hz) == 16 && offsetof(Readings, measured_hz) == 20);
static_assert(offsetof(Readings, milli_c) == 24 && offsetof(Readings, paired) == 28);
static_assert(sizeof(Summary) == 56 && alignof(Summary) == 8);
static_assert(offsetof(Summary, average) == 0 && offsetof(Summary, average_tenth) == 8);
static_assert(offsetof(Summary, core_uv) == 16 && offsetof(Summary, core_ua) == 24);
static_assert(offsetof(Summary, arm_mhz) == 32 && offsetof(Summary, measured_mhz) == 36);
static_assert(offsetof(Summary, peak) == 40 && offsetof(Summary, peak_tenth) == 44);
static_assert(offsetof(Summary, degrees) == 48 && offsetof(Summary, degree_tenth) == 52);

extern "C" {
Schedule pectin_dvfs_reporting(uint64_t now_ns, uint32_t period_s, bool enabled, uint32_t sample_ms,
                               uint32_t multiplier) noexcept;
void pectin_dvfs_tick(Schedule *, uint64_t now_ns, bool enabled, uint32_t sample_ms,
                      uint32_t multiplier) noexcept;
// The callback reads only its arguments and the native thread's separate
// state label and lifetime counters. It must neither reenter nor retain data.
void pectin_dvfs_summary(const Table *, Load *, const uint64_t times[kMaxLevels], const Readings *,
                         char text[kMaxLevels * 14], void (*log)(const Summary *, const char *) noexcept) noexcept;
Startup pectin_dvfs_start(Table *, Options) noexcept;
uint32_t pectin_dvfs_nearest(const Table *, uint64_t hz) noexcept;
ArmReply pectin_dvfs_arm_reply(const Table *, uint32_t request, uint32_t actual, uint32_t previous,
                               uint64_t failures, uint32_t consecutive) noexcept;
V3dCheck pectin_dvfs_check_v3d(uint32_t target, uint32_t current) noexcept;
uint32_t pectin_dvfs_sample(Load *, uint64_t now_ns, uint64_t tick_ns, const uint32_t idle[kMaxCpus],
                            uint32_t valid, uint32_t cpu_count) noexcept;
void pectin_dvfs_account(uint64_t times[kMaxLevels], uint64_t *previous_ns, uint32_t level,
                         uint32_t count, uint64_t now_ns) noexcept;
uint32_t pectin_dvfs_evaluate(const Table *, Params, State *, uint32_t busiest, uint32_t cap) noexcept;
uint32_t pectin_dvfs_format(const Table *, const uint64_t *times, char *buf, uint32_t cap) noexcept;
}

#if defined(PECTIN_RUST_POWER) || defined(PECTIN_CPP_REFERENCE)
// The fixture and retained mailbox supply whole percentages within the boot limits.
inline Params make_params(uint32_t up, uint32_t down) noexcept {
    Table table{};
    Options options{};
    options.up_percent = up / 10u;
    options.down_factor = down;
    return pectin_dvfs_start(&table, options).params;
}
inline void build_table(uint32_t min, uint32_t max, Table &table) noexcept {
    Options options{};
    options.min_hz = min;
    options.max_hz = max;
    (void)pectin_dvfs_start(&table, options);
}
inline bool ack_accepted(uint32_t req, uint32_t ack) noexcept {
    const Table table{};
    return pectin_dvfs_arm_reply(&table, req, ack, 0, 0, 0).accepted;
}
inline bool ack_exact(uint32_t req, uint32_t ack) noexcept { return pectin_dvfs_check_v3d(req, ack).exact; }
#endif
inline uint32_t nearest_index(const Table &table, uint64_t hz) noexcept {
    return pectin_dvfs_nearest(&table, hz);
}
inline uint32_t index_of_rate(const Table &table, uint32_t hz) noexcept { return nearest_index(table, hz); }
// The mailbox comparison and the host fixture submit one valid CPU per window.
inline uint32_t load_permille(uint32_t prev, uint32_t now, uint64_t tick_ns, uint64_t elapsed_ns) noexcept {
    Load load{};
    load.prev_idle[0] = prev;
    const uint32_t idle[kMaxCpus] = {now};
    return pectin_dvfs_sample(&load, elapsed_ns, tick_ns, idle, 1, 1);
}
inline uint32_t evaluate(const Table &table, Params params, State &state, uint32_t busiest, uint32_t cap) noexcept {
    return pectin_dvfs_evaluate(&table, params, &state, busiest, cap);
}
inline uint32_t format_time_in_state(const Table &table, const uint64_t times[kMaxLevels],
                                     char *buf, uint32_t cap) noexcept {
    return pectin_dvfs_format(&table, times, buf, cap);
}

} // namespace pectin::dvfs

namespace pectin::cpu_report {

struct OperatingPoint {
    uint32_t hz, sram_mv;
};
static_assert(sizeof(OperatingPoint) == 8 && alignof(OperatingPoint) == 4 && offsetof(OperatingPoint, sram_mv) == 4);

extern "C" bool pectin_dvfs_encode(const dvfs::Table *, OperatingPoint *) noexcept;
inline bool encode(const dvfs::Table &rates, OperatingPoint (&points)[dvfs::kMaxLevels]) noexcept {
    return pectin_dvfs_encode(&rates, points);
}

bool start(const dvfs::Table &rates, uint32_t current_hz) noexcept;
void acknowledged(uint32_t hz) noexcept;

} // namespace pectin::cpu_report
