// The workload calls these adapters instead of the three native entry points.
// Copy the input on every call so resets performed by the workload also apply to C.
#include "../../media/hevc/src/pace.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

int original_workload(void);
void reference_seen(struct pace *, int64_t, unsigned);
void reference_took(struct pace *, uint32_t);
bool reference_wants(struct pace *, unsigned, bool, bool, bool);

static unsigned picture;
static int64_t timestamp;

static void compare(const char *function, const char *field, int64_t c, int64_t rust) {
    if (c == rust) return;
    fprintf(stderr, "%s mismatch at picture %u, timestamp %" PRId64 " us: %s C=%" PRId64 " Rust=%" PRId64 "\n",
            function, picture, timestamp, field, c, rust);
    exit(EXIT_FAILURE);
}

static void check_state(const char *function, const struct pace *c, const struct pace *rust) {
    // Compare fields, never padding.
#define FIELD(name) compare(function, #name, c->name, rust->name)
    FIELD(count);
    FIELD(next);
    FIELD(cost);
    FIELD(costs);
    FIELD(newest);
    FIELD(behind);
    FIELD(dropped);
#undef FIELD
    for (unsigned i = 0; i < PACE_WINDOW; ++i) {
        if (c->seen[i].at == rust->seen[i].at && c->seen[i].level == rust->seen[i].level) continue;
        fprintf(stderr, "History slot %u: ", i);
        compare(function, "seen.at", c->seen[i].at, rust->seen[i].at);
        compare(function, "seen.level", c->seen[i].level, rust->seen[i].level);
    }
}

void checked_seen(struct pace *p, int64_t at, unsigned level) {
    ++picture;
    timestamp = at;
    struct pace c = *p;
    reference_seen(&c, at, level);
    pace_seen(p, at, level);
    check_state("pace_seen", &c, p);
}

void checked_took(struct pace *p, uint32_t us) {
    struct pace c = *p;
    reference_took(&c, us);
    pace_took(p, us);
    check_state("pace_took", &c, p);
}

bool checked_wants(struct pace *p, unsigned level, bool key, bool joins, bool in_time) {
    struct pace c = *p;
    const bool expected = reference_wants(&c, level, key, joins, in_time);
    const bool actual = pace_wants(p, level, key, joins, in_time);
    compare("pace_wants", "return", expected, actual);
    check_state("pace_wants", &c, p);
    return actual;
}

int main(void) {
    if (original_workload()) return EXIT_FAILURE;
    printf("PASS C/Rust parity for %u original pictures\n", picture);
    picture = 0;
    struct pace state = {0};
    const unsigned levels[] = {0, 3, 2, 3, 1, 3, 2, 3};
    const int64_t jumps[] = {1000000, -1000000, 1000001, -1000001};
    int64_t at = 0;
    for (unsigned i = 0; i < 4096; ++i) {
        const unsigned level = i % 101 == 0 ? UINT32_MAX : levels[i % 8];
        const bool key = i % 240 == 0, joins = i % 3 != 0, in_time = i % 127 != 0;
        // Cross both reset thresholds, wrap the history and repeat some timestamps.
        if (i % 512 == 0) at += jumps[i / 512 % 4];
        else if (i % 17) at += 8333;

        checked_seen(&state, at, level);
        if (checked_wants(&state, level, key, joins, in_time)) {
            const uint32_t cost = i % 509 == 0 ? UINT32_MAX : (i / 256 % 2 ? 5003 : 26007);
            checked_took(&state, cost);
        }
    }
    printf("PASS C/Rust parity for %u additional pictures\n", picture);
    return 0;
}
