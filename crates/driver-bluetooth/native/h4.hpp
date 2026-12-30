#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin { struct IoPages; }
namespace pectin::bt {

struct HcdReservation {
    uint32_t address, size, crc32;
    bool valid;
    uint64_t page_mask;
};
static_assert(sizeof(HcdReservation) == 24 && alignof(HcdReservation) == 8);
static_assert(offsetof(HcdReservation, address) == 0 && offsetof(HcdReservation, size) == 4);
static_assert(offsetof(HcdReservation, crc32) == 8 && offsetof(HcdReservation, valid) == 12);
static_assert(offsetof(HcdReservation, page_mask) == 16);

// The asynchronous bring-up thread lends the UART and verified firmware
// mappings only until the synchronous operation returns.
enum class BootFailure : uint8_t { romReset, minidriver, firmwareReset, operationalBaud, verification };

struct BootController {
    const void *uart;
    uint32_t (*read)(const void *, uint32_t) noexcept;
    void (*write)(const void *, uint32_t, uint32_t) noexcept;
    uint64_t (*now)() noexcept;
    void (*delay_us)(uint32_t) noexcept;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*failed)(const void *, BootFailure) noexcept;
    void (*ready)(uint32_t) noexcept;
    void (*truncated)(uint32_t, uint32_t) noexcept;
    void (*rejected)(uint32_t, uint16_t, uint8_t) noexcept;
    void (*version)(uint32_t, uint8_t, uint16_t, uint16_t, uint16_t) noexcept;
    void (*address)(const uint8_t *) noexcept;
};

extern "C" {
bool pectin_bluetooth_map_hcd(HcdReservation, void *region,
                              bool (*map)(void *, const IoPages *, size_t) noexcept,
                              uint32_t (*read)(const void *, uint32_t) noexcept, uint32_t *crc) noexcept;
bool pectin_bluetooth_upload(const BootController *, const void *hcd, uint32_t size) noexcept;
bool pectin_bluetooth_finish(const BootController *, const uint8_t (*mac)[6], bool found) noexcept;
}

static_assert(sizeof(BootFailure) == 1 && alignof(BootFailure) == 1);
static_assert(uint8_t(BootFailure::romReset) == 0 && uint8_t(BootFailure::minidriver) == 1);
static_assert(uint8_t(BootFailure::firmwareReset) == 2 && uint8_t(BootFailure::operationalBaud) == 3);
static_assert(uint8_t(BootFailure::verification) == 4);
static_assert(sizeof(BootController) == 96 && alignof(BootController) == 8);
static_assert(offsetof(BootController, uart) == 0 && offsetof(BootController, read) == 8);
static_assert(offsetof(BootController, write) == 16 && offsetof(BootController, now) == 24);
static_assert(offsetof(BootController, delay_us) == 32 && offsetof(BootController, sleep_ms) == 40);
static_assert(offsetof(BootController, failed) == 48 && offsetof(BootController, ready) == 56);
static_assert(offsetof(BootController, truncated) == 64 && offsetof(BootController, rejected) == 72);
static_assert(offsetof(BootController, version) == 80 && offsetof(BootController, address) == 88);

enum class Publication : uint8_t { Unchanged = 0, Counters = 1, WithChip = 2 };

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
static_assert(sizeof(Publication) == 1 && alignof(Publication) == 1);

enum class Channel : uint8_t { rx, tx, state };

struct ByteRing {
    uint8_t *bytes;
    uint32_t *head, *tail, *count;
};

// Same fields and layout as the original service from reported_baud
// through active. The diagnostic BlueTool flag remains outside this view.
struct PortSession {
    uint32_t baud, bits, parity, stops, flow, latency;
    uint8_t xon, xoff;
    bool acquired, active;
};

struct PortView {
    ByteRing rx, tx;
    uint32_t *flags;
    uint64_t *last_rx;
    bool *deliver;
    H4Receive *receiver;
    H4Commands *sent;
    ChipReports *reports;
    uint8_t (*packet)[264];
    uint32_t *used;
    PortSession *session;
};

struct PortEffects {
    void *context;
    uint32_t (*status)(void *) noexcept;
    uint8_t (*receive)(void *) noexcept;
    void (*transmit)(void *, uint8_t) noexcept;
    uint64_t (*now)() noexcept;
    void (*wake)(void *, Channel) noexcept;
    void (*account)(void *, bool) noexcept;
    void (*probe)(uint16_t) noexcept;
    void (*select_client)(void *, bool) noexcept;
};

struct LockedPort {
    PortView port;
    PortEffects io;
};

enum class PortSchedule : uint8_t { progress, interrupt, poll };
enum class PortStatus : uint8_t { ready, closed, wait };
enum class PortAction : uint8_t { done, closed, wake_worker };

struct PortWork {
    uint64_t sleep_ns;
    PortSchedule schedule;
    uint8_t interrupts, ready;
};

struct PortTransfer {
    uint32_t count;
    PortStatus status;
    bool resume;
};

static_assert(sizeof(Channel) == 1 && alignof(Channel) == 1);
static_assert(uint8_t(Channel::rx) == 0 && uint8_t(Channel::tx) == 1 && uint8_t(Channel::state) == 2);
static_assert(sizeof(ByteRing) == 32 && alignof(ByteRing) == 8);
static_assert(offsetof(ByteRing, bytes) == 0 && offsetof(ByteRing, head) == 8);
static_assert(offsetof(ByteRing, tail) == 16 && offsetof(ByteRing, count) == 24);
static_assert(sizeof(PortView) == 136 && alignof(PortView) == 8);
static_assert(offsetof(PortView, rx) == 0 && offsetof(PortView, tx) == 32);
static_assert(offsetof(PortView, flags) == 64 && offsetof(PortView, last_rx) == 72);
static_assert(offsetof(PortView, deliver) == 80 && offsetof(PortView, receiver) == 88);
static_assert(offsetof(PortView, sent) == 96 && offsetof(PortView, reports) == 104);
static_assert(offsetof(PortView, packet) == 112 && offsetof(PortView, used) == 120);
static_assert(sizeof(PortEffects) == 72 && alignof(PortEffects) == 8);
static_assert(offsetof(PortEffects, context) == 0 && offsetof(PortEffects, status) == 8);
static_assert(offsetof(PortEffects, receive) == 16 && offsetof(PortEffects, transmit) == 24);
static_assert(offsetof(PortEffects, now) == 32 && offsetof(PortEffects, wake) == 40);
static_assert(offsetof(PortEffects, account) == 48 && offsetof(PortEffects, probe) == 56);
static_assert(offsetof(PortView, session) == 128 && offsetof(PortEffects, select_client) == 64);
static_assert(sizeof(LockedPort) == 208 && alignof(LockedPort) == 8);
static_assert(offsetof(LockedPort, port) == 0 && offsetof(LockedPort, io) == 136);
static_assert(sizeof(PortSession) == 28 && alignof(PortSession) == 4);
static_assert(offsetof(PortSession, baud) == 0 && offsetof(PortSession, bits) == 4);
static_assert(offsetof(PortSession, parity) == 8 && offsetof(PortSession, stops) == 12);
static_assert(offsetof(PortSession, flow) == 16 && offsetof(PortSession, latency) == 20);
static_assert(offsetof(PortSession, xon) == 24 && offsetof(PortSession, xoff) == 25);
static_assert(offsetof(PortSession, acquired) == 26 && offsetof(PortSession, active) == 27);
static_assert(sizeof(PortSchedule) == 1 && alignof(PortSchedule) == 1);
static_assert(uint8_t(PortSchedule::progress) == 0 && uint8_t(PortSchedule::interrupt) == 1 &&
              uint8_t(PortSchedule::poll) == 2);
static_assert(sizeof(PortStatus) == 1 && alignof(PortStatus) == 1);
static_assert(uint8_t(PortStatus::ready) == 0 && uint8_t(PortStatus::closed) == 1 && uint8_t(PortStatus::wait) == 2);
static_assert(sizeof(PortAction) == 1 && alignof(PortAction) == 1);
static_assert(uint8_t(PortAction::done) == 0 && uint8_t(PortAction::closed) == 1 && uint8_t(PortAction::wake_worker) == 2);
static_assert(sizeof(PortWork) == 16 && alignof(PortWork) == 8);
static_assert(offsetof(PortWork, sleep_ns) == 0 && offsetof(PortWork, schedule) == 8);
static_assert(offsetof(PortWork, interrupts) == 9 && offsetof(PortWork, ready) == 10);
static_assert(sizeof(PortTransfer) == 8 && alignof(PortTransfer) == 4);
static_assert(offsetof(PortTransfer, count) == 0 && offsetof(PortTransfer, status) == 4);
static_assert(offsetof(PortTransfer, resume) == 5);

extern "C" {
Publication pectin_bluetooth_publication(const ChipReports *before, const ChipReports *report) noexcept;
uint32_t pectin_bluetooth_initialize(PortSession *) noexcept;

// The caller holds the port lock and supplies 16 KiB RX and 8 KiB TX
// allocations. Only the count bytes starting at each head are readable.
PortWork pectin_bluetooth_pump(LockedPort *, bool bluetool, bool irq, uint64_t *last_io) noexcept;
void pectin_bluetooth_acquire(LockedPort *, const char (*process)[32]) noexcept;
bool pectin_bluetooth_release(LockedPort *) noexcept;
bool pectin_bluetooth_set_state(LockedPort *, uint32_t value, uint32_t mask) noexcept;
PortStatus pectin_bluetooth_watch(const PortSession *, uint32_t flags, uint32_t desired, uint32_t mask) noexcept;
uint32_t pectin_bluetooth_next(const PortSession *, uint32_t received) noexcept;
PortAction pectin_bluetooth_execute(LockedPort *, uint32_t event, uint32_t data, bool bluetool) noexcept;
uint32_t pectin_bluetooth_request(const PortSession *, uint32_t event, uint32_t rx, uint32_t tx) noexcept;
PortTransfer pectin_bluetooth_enqueue(LockedPort *, const uint8_t *input, uint32_t length, bool bluetool) noexcept;
PortTransfer pectin_bluetooth_dequeue(LockedPort *, uint8_t *output, uint32_t length, uint32_t min, bool event) noexcept;
}

} // namespace pectin::bt
