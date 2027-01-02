#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin { struct IoMapping; }
namespace pectin::bt {

extern "C" {
bool pectin_bluetooth_map_hcd(IoMapping *) noexcept;
void pectin_bluetooth_pins(const void *, bool d0) noexcept;
bool pectin_bluetooth_upload(const void *, const IoMapping *) noexcept;
bool pectin_bluetooth_finish(const void *, const uint8_t (*)[6], bool found) noexcept;
}

struct H4Data {
    uint16_t remaining;
    uint8_t header, low, type;
};

struct H4Commands {
    H4Data data;
    uint8_t header, remaining;
    uint16_t opcode;
};

struct ChipReports {
    uint32_t queries, replies, substituted;
    uint32_t cancels, cancelReplies, withheld;
    uint32_t completionsWithheld;
    uint32_t openCancels;
    bool completionDue;
    uint8_t status, chip, length;
};

struct H4Receive {
    H4Data data;
    uint8_t packet[3 + 255];
    uint16_t used;
    uint8_t passthrough;
};

static_assert(sizeof(H4Data) == 6 && alignof(H4Data) == 2);
static_assert(offsetof(H4Data, remaining) == 0 && offsetof(H4Data, header) == 2);
static_assert(offsetof(H4Data, low) == 3 && offsetof(H4Data, type) == 4);
static_assert(sizeof(H4Commands) == 10 && alignof(H4Commands) == 2);
static_assert(offsetof(H4Commands, data) == 0 && offsetof(H4Commands, header) == 6);
static_assert(offsetof(H4Commands, remaining) == 7 && offsetof(H4Commands, opcode) == 8);
static_assert(sizeof(ChipReports) == 36 && alignof(ChipReports) == 4);
static_assert(offsetof(ChipReports, queries) == 0 && offsetof(ChipReports, replies) == 4);
static_assert(offsetof(ChipReports, substituted) == 8 && offsetof(ChipReports, cancels) == 12);
static_assert(offsetof(ChipReports, cancelReplies) == 16 && offsetof(ChipReports, withheld) == 20);
static_assert(offsetof(ChipReports, completionsWithheld) == 24 && offsetof(ChipReports, openCancels) == 28);
static_assert(offsetof(ChipReports, completionDue) == 32 && offsetof(ChipReports, status) == 33);
static_assert(offsetof(ChipReports, chip) == 34 && offsetof(ChipReports, length) == 35);
static_assert(sizeof(H4Receive) == 268 && alignof(H4Receive) == 2);
static_assert(offsetof(H4Receive, data) == 0 && offsetof(H4Receive, packet) == 6);
static_assert(offsetof(H4Receive, used) == 264 && offsetof(H4Receive, passthrough) == 266);

struct PortSession {
    uint32_t baud, bits, parity, stops, flow, latency;
    uint8_t xon, xoff;
    bool acquired, active;
};

static_assert(sizeof(PortSession) == 28 && alignof(PortSession) == 4);
static_assert(offsetof(PortSession, baud) == 0 && offsetof(PortSession, bits) == 4);
static_assert(offsetof(PortSession, parity) == 8 && offsetof(PortSession, stops) == 12);
static_assert(offsetof(PortSession, flow) == 16 && offsetof(PortSession, latency) == 20);
static_assert(offsetof(PortSession, xon) == 24 && offsetof(PortSession, xoff) == 25);
static_assert(offsetof(PortSession, acquired) == 26 && offsetof(PortSession, active) == 27);
extern "C" {
uint32_t pectin_bluetooth_initialize(PortSession *) noexcept;
void pectin_bluetooth_worker(void *);
int32_t pectin_bluetooth_acquire(void *, bool);
int32_t pectin_bluetooth_release(void *);
int32_t pectin_bluetooth_set_state(void *, uint32_t, uint32_t);
uint32_t pectin_bluetooth_get_state(void *);
int32_t pectin_bluetooth_watch(void *, uint32_t *, uint32_t);
uint32_t pectin_bluetooth_next(void *);
int32_t pectin_bluetooth_execute(void *, uint32_t, uint32_t);
int32_t pectin_bluetooth_request(void *, uint32_t, uint32_t *);
int32_t pectin_bluetooth_enqueue_event(void *, uint32_t, uint32_t, bool);
int32_t pectin_bluetooth_dequeue_event(void *, uint32_t *, uint32_t *, bool);
int32_t pectin_bluetooth_enqueue(void *, uint8_t *, uint32_t, uint32_t *, bool);
int32_t pectin_bluetooth_dequeue(void *, uint8_t *, uint32_t, uint32_t *, uint32_t);
}

} // namespace pectin::bt
