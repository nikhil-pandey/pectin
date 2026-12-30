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

struct H4Commands;
struct ChipReports;
struct H4Receive;
struct Delivery {
    const uint8_t *bytes;
    uint32_t count;
};

// An empty result needs another byte. Otherwise answered is the opcode of
// a local response, or zero to forward the borrowed command to the chip.
struct BlueToolPacket {
    const uint8_t *bytes;
    uint32_t count;
    uint16_t answered;
};

enum class Publication : uint8_t { Unchanged = 0, Counters = 1, WithChip = 2 };

// The service zeroes both parsers and the report at allocation. Its port
// lock protects these borrows. Discard advances a local copy of H4Commands.
extern "C" {
bool pectin_bluetooth_is_bluetool(const char (*process)[32]) noexcept;
BlueToolPacket pectin_bluetooth_bluetool_command(uint8_t (*packet)[264], uint32_t *used, uint8_t byte) noexcept;
Publication pectin_bluetooth_publication(const ChipReports *before, const ChipReports *report) noexcept;
bool pectin_bluetooth_commands_idle(const H4Commands *) noexcept;
uint16_t pectin_bluetooth_command(H4Commands *, uint8_t byte) noexcept;
void pectin_bluetooth_sent(ChipReports *, uint16_t opcode) noexcept;
bool pectin_bluetooth_receive_idle(const H4Receive *) noexcept;
Delivery pectin_bluetooth_receive(H4Receive *, const uint8_t *byte, ChipReports *) noexcept;
}

struct H4Data {
    uint16_t remaining;
    uint8_t header, low, type;
};

struct H4Commands {
    H4Data data;
    uint8_t header, remaining;
    uint16_t opcode;

    bool idle() const { return pectin_bluetooth_commands_idle(this); }
    uint16_t command(uint8_t b) { return pectin_bluetooth_command(this, b); }
};

struct ChipReports {
    uint32_t queries, replies, substituted;
    uint32_t cancels, cancelReplies, withheld;
    uint32_t completionsWithheld;
    uint32_t openCancels;
    bool completionDue;
    uint8_t status, chip, length;

    void sent(uint16_t opcode) { pectin_bluetooth_sent(this, opcode); }
};

struct H4Receive {
    H4Data data;
    uint8_t packet[3 + 255];
    uint16_t used;
    uint8_t passthrough;

    bool idle() const { return pectin_bluetooth_receive_idle(this); }

    template<class Write>
    void receive(uint8_t b, ChipReports &report, Write write) {
        // Consume the input byte, packet or static response synchronously.
        // Only events (at least a three-byte header) hold used through the write.
        const auto delivery = pectin_bluetooth_receive(this, &b, &report);
        if (!delivery.count) return;
        write(delivery.bytes, delivery.count);
        if (delivery.count > 1) used = 0;
    }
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
static_assert(sizeof(Delivery) == 16 && alignof(Delivery) == 8);
static_assert(offsetof(Delivery, bytes) == 0 && offsetof(Delivery, count) == 8);
static_assert(sizeof(BlueToolPacket) == 16 && alignof(BlueToolPacket) == 8);
static_assert(offsetof(BlueToolPacket, bytes) == 0 && offsetof(BlueToolPacket, count) == 8);
static_assert(offsetof(BlueToolPacket, answered) == 12);
static_assert(sizeof(Publication) == 1 && alignof(Publication) == 1);

} // namespace pectin::bt
