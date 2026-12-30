#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::bt {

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
};

struct LockedPort {
    PortView port;
    PortEffects io;
};

struct PortWork {
    bool progress;
    uint8_t interrupts;
};

struct PortRead {
    uint32_t count;
    bool resume;
};

static_assert(sizeof(Channel) == 1 && alignof(Channel) == 1);
static_assert(uint8_t(Channel::rx) == 0 && uint8_t(Channel::tx) == 1 && uint8_t(Channel::state) == 2);
static_assert(sizeof(ByteRing) == 32 && alignof(ByteRing) == 8);
static_assert(offsetof(ByteRing, bytes) == 0 && offsetof(ByteRing, head) == 8);
static_assert(offsetof(ByteRing, tail) == 16 && offsetof(ByteRing, count) == 24);
static_assert(sizeof(PortView) == 128 && alignof(PortView) == 8);
static_assert(offsetof(PortView, rx) == 0 && offsetof(PortView, tx) == 32);
static_assert(offsetof(PortView, flags) == 64 && offsetof(PortView, last_rx) == 72);
static_assert(offsetof(PortView, deliver) == 80 && offsetof(PortView, receiver) == 88);
static_assert(offsetof(PortView, sent) == 96 && offsetof(PortView, reports) == 104);
static_assert(offsetof(PortView, packet) == 112 && offsetof(PortView, used) == 120);
static_assert(sizeof(PortEffects) == 64 && alignof(PortEffects) == 8);
static_assert(offsetof(PortEffects, context) == 0 && offsetof(PortEffects, status) == 8);
static_assert(offsetof(PortEffects, receive) == 16 && offsetof(PortEffects, transmit) == 24);
static_assert(offsetof(PortEffects, now) == 32 && offsetof(PortEffects, wake) == 40);
static_assert(offsetof(PortEffects, account) == 48 && offsetof(PortEffects, probe) == 56);
static_assert(sizeof(LockedPort) == 192 && alignof(LockedPort) == 8);
static_assert(offsetof(LockedPort, port) == 0 && offsetof(LockedPort, io) == 128);
static_assert(sizeof(PortWork) == 2 && alignof(PortWork) == 1);
static_assert(offsetof(PortWork, progress) == 0 && offsetof(PortWork, interrupts) == 1);
static_assert(sizeof(PortRead) == 8 && alignof(PortRead) == 4);
static_assert(offsetof(PortRead, count) == 0 && offsetof(PortRead, resume) == 4);

// The caller holds the port lock and supplies 16 KiB RX and 8 KiB TX
// allocations. Only the count bytes starting at each head are readable.
extern "C" {
bool pectin_bluetooth_is_bluetool(const char (*process)[32]) noexcept;
Publication pectin_bluetooth_publication(const ChipReports *before, const ChipReports *report) noexcept;
PortWork pectin_bluetooth_pump(LockedPort *, bool acquired, bool active, bool bluetool, bool rx_only) noexcept;
void pectin_bluetooth_discard(LockedPort *, bool rx, bool tx) noexcept;
uint32_t pectin_bluetooth_enqueue(LockedPort *, const uint8_t *input, uint32_t length, bool bluetool) noexcept;
PortRead pectin_bluetooth_dequeue(LockedPort *, uint8_t *output, uint32_t length, bool event) noexcept;
}

} // namespace pectin::bt
