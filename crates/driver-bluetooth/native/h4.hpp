#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::bt {

struct HcdRecord {
    uint16_t opcode;
    uint8_t length;
    bool truncated;
};

enum class CommandReply : uint8_t { Ignore = 0, Success = 1, Failure = 2 };

struct BaudPayload {
    uint8_t bytes[6];
};

// Firmware bring-up lends local copies only. The event buffer contains
// exactly length initialized bytes, including for a short or empty event.
extern "C" {
HcdRecord pectin_bluetooth_hcd_record(const uint8_t (*header)[3], uint32_t remaining) noexcept;
CommandReply pectin_bluetooth_command_reply(uint16_t opcode, uint8_t event,
                                             const uint8_t *parameters, uint8_t length) noexcept;
BaudPayload pectin_bluetooth_baud_payload(uint32_t baud) noexcept;
}

static_assert(sizeof(HcdRecord) == 4 && alignof(HcdRecord) == 2);
static_assert(offsetof(HcdRecord, opcode) == 0 && offsetof(HcdRecord, length) == 2);
static_assert(offsetof(HcdRecord, truncated) == 3);
static_assert(sizeof(CommandReply) == 1 && alignof(CommandReply) == 1);
static_assert(sizeof(BaudPayload) == 6 && alignof(BaudPayload) == 1);
static_assert(offsetof(BaudPayload, bytes) == 0);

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
