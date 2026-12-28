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

extern "C" {
Params pectin_dvfs_params(uint32_t up_permille, uint32_t down_factor) noexcept;
void pectin_dvfs_build(uint32_t min_hz, uint32_t max_hz, Table *) noexcept;
uint32_t pectin_dvfs_nearest(const Table *, uint64_t hz) noexcept;
bool pectin_dvfs_accepted(uint32_t request, uint32_t actual) noexcept;
bool pectin_dvfs_exact(uint32_t request, uint32_t actual) noexcept;
uint32_t pectin_dvfs_load(uint32_t previous, uint32_t now, uint64_t tick_ns, uint64_t elapsed_ns) noexcept;
uint32_t pectin_dvfs_sample(Load *, uint64_t now_ns, uint64_t tick_ns, const uint32_t idle[kMaxCpus],
                            uint32_t valid, uint32_t cpu_count) noexcept;
void pectin_dvfs_account(uint64_t times[kMaxLevels], uint64_t *previous_ns, uint32_t level,
                         uint32_t count, uint64_t now_ns) noexcept;
uint32_t pectin_dvfs_evaluate(const Table *, Params, State *, uint32_t busiest, uint32_t cap) noexcept;
uint32_t pectin_dvfs_format(const Table *, const uint64_t *times, char *buf, uint32_t cap) noexcept;
}

inline Params make_params(uint32_t up, uint32_t down) noexcept { return pectin_dvfs_params(up, down); }
inline void build_table(uint32_t min, uint32_t max, Table &table) noexcept {
    pectin_dvfs_build(min, max, &table);
}
inline uint32_t nearest_index(const Table &table, uint64_t hz) noexcept {
    return pectin_dvfs_nearest(&table, hz);
}
inline uint32_t index_of_rate(const Table &table, uint32_t hz) noexcept { return nearest_index(table, hz); }
inline bool ack_accepted(uint32_t req, uint32_t ack) noexcept { return pectin_dvfs_accepted(req, ack); }
inline bool ack_exact(uint32_t req, uint32_t ack) noexcept { return pectin_dvfs_exact(req, ack); }
inline uint32_t load_permille(uint32_t prev, uint32_t now, uint64_t tick_ns, uint64_t elapsed_ns) noexcept {
    return pectin_dvfs_load(prev, now, tick_ns, elapsed_ns);
}
inline uint32_t evaluate(const Table &table, Params params, State &state, uint32_t busiest, uint32_t cap) noexcept {
    return pectin_dvfs_evaluate(&table, params, &state, busiest, cap);
}
inline uint32_t format_time_in_state(const Table &table, const uint64_t times[kMaxLevels],
                                     char *buf, uint32_t cap) noexcept {
    return pectin_dvfs_format(&table, times, buf, cap);
}

#ifdef PECTIN_RUST_POWER
// Standalone operations used only by the governor workload.
extern "C" {
uint32_t pectin_dvfs_cap(const Table *, uint32_t cap) noexcept;
void pectin_dvfs_collapse(Table *) noexcept;
uint32_t pectin_dvfs_append(char *buf, uint32_t cap, uint32_t pos, uint64_t value) noexcept;
}
inline Params default_params() noexcept { return make_params(kDefaultUpPermille, kDefaultDownFactor); }
inline uint32_t cap_index(const Table &table, uint32_t cap) noexcept { return pectin_dvfs_cap(&table, cap); }
inline void collapse_to_endpoints(Table &table) noexcept { pectin_dvfs_collapse(&table); }
inline uint32_t append_dec(char *buf, uint32_t cap, uint32_t pos, uint64_t value) noexcept {
    return pectin_dvfs_append(buf, cap, pos, value);
}
#endif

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
