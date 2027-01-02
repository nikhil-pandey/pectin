#include "cyw43455_link.hpp"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <vector>

// Runs the real ControlLink against a simulated firmware and SDIO time limit.
namespace {

using namespace pectin;
using namespace pectin::wifi;

#define CHECK(condition) do { \
    if (!(condition)) { \
        std::fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); \
        std::abort(); \
    } \
} while (false)

constexpr uint64_t kTransportLimitUs = 7000000; // Bcm2712Host::begin_firmware_probe
constexpr unsigned kAllChannels = 36;
constexpr unsigned kInterruptSlots = 128; // XNU's kIOSharedInterruptControllerDefaultVectors
constexpr uint8_t kSsid[]{'P', 'i', '5'};
constexpr uint8_t kBssid[]{2, 0x7a, 0xa4, 0x93, 0xcd, 0xe0};
constexpr uint8_t kRsn[]{48, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0};
constexpr uint16_t kChannel100 = 0xd064;

struct Firmware {
    struct Packet {
        uint64_t at;
        std::vector<uint8_t> bytes;
    };
    std::deque<Packet> frames;
    std::vector<uint8_t> reading;
    size_t read_offset = 0;
    uint8_t credit = 8;
    uint64_t deadline = 0;
    uint64_t channel_us = 110000;
    unsigned visible_from_scan = 0; // Number of the first scan that finds the network. 0 is never.
    std::vector<unsigned> scans;    // Channels in each scan.
    std::vector<uint8_t> name{kSsid, kSsid + sizeof(kSsid)};
    bool halt_report = false;
    unsigned joins = 0;
    unsigned data_frames = 0;
    uint8_t flow = 0; // Stopped priorities.
    uint8_t last_priority = 0;

    bool alive() const { return test_clock_us < deadline; }
    bool ready() const { return !frames.empty() && frames.front().at <= test_clock_us; }

    void push(uint64_t at, uint8_t channel, const std::vector<uint8_t> &body) {
        std::vector<uint8_t> frame(kSdpcmHeader + body.size());
        pack_sdpcm_control(frame.data(), static_cast<uint16_t>(frame.size()), 0);
        frame[5] = channel;
        frame[8] = flow;
        frame[9] = credit;
        std::copy(body.begin(), body.end(), frame.begin() + kSdpcmHeader);
        const auto later = std::find_if(frames.begin(), frames.end(),
                                        [&](const Packet &other) { return other.at > at; });
        frames.insert(later, {at, frame});
    }

    void push_event(uint64_t at, uint32_t type, uint32_t status, const std::vector<uint8_t> &payload) {
        constexpr unsigned bdc = 4, message = 24, details = 48;
        std::vector<uint8_t> body(bdc + message + details + payload.size());
        body[0] = 0x20;
        auto *event = &body[bdc];
        const uint8_t header[]{0x88, 0x6c, 0x80, 0x01};
        std::copy(header, header + 4, event + 12);
        event[20] = 0x10;
        event[21] = 0x18;
        event[23] = 1;
        auto *fields = event + message;
        const auto big_endian = [&](unsigned at_byte, uint32_t value) {
            for (unsigned i = 0; i < 4; ++i) fields[at_byte + i] = static_cast<uint8_t>(value >> (24 - 8 * i));
        };
        big_endian(4, type);
        big_endian(8, status);
        big_endian(20, static_cast<uint32_t>(payload.size()));
        std::copy(kBssid, kBssid + 6, fields + 24);
        std::copy(payload.begin(), payload.end(), fields + details);
        push(at, kSdpcmEventChannel, body);
    }

    void push_scan_event(uint64_t at, uint32_t status, uint16_t id, const std::vector<uint8_t> &record) {
        std::vector<uint8_t> result(12 + record.size());
        store_le32(&result[0], static_cast<uint32_t>(result.size()));
        store_le16(&result[8], id);
        store_le16(&result[10], record.empty() ? 0 : 1);
        std::copy(record.begin(), record.end(), result.begin() + 12);
        push_event(at, kEscanEvent, status, result);
    }

    // The credit for more frames arrives with the next frame from the firmware, here an answer after 5 ms.
    void data() {
        ++data_frames;
        std::vector<uint8_t> answer(4 + 60);
        answer[0] = 0x20;
        push(test_clock_us + 5000, kSdpcmDataChannel, answer);
    }

    std::vector<uint8_t> network() const {
        std::vector<uint8_t> bss(128 + sizeof(kRsn));
        store_le32(&bss[0], 109);
        store_le32(&bss[4], static_cast<uint32_t>(bss.size()));
        std::copy(kBssid, kBssid + 6, &bss[8]);
        bss[18] = static_cast<uint8_t>(name.size());
        std::copy(name.begin(), name.end(), bss.begin() + 19);
        store_le16(&bss[72], kChannel100);
        store_le16(&bss[78], static_cast<uint16_t>(-50));
        bss[88] = 100;
        store_le16(&bss[116], 128);
        store_le32(&bss[120], sizeof(kRsn));
        std::copy(kRsn, kRsn + sizeof(kRsn), &bss[128]);
        return bss;
    }

    void command(const uint8_t *frame) {
        credit = static_cast<uint8_t>(frame[4] + 9);
        if (frame[5] == kSdpcmDataChannel) {
            last_priority = frame[13];
            return data();
        }
        const uint8_t *bcdc = frame + kSdpcmHeader, *data = bcdc + kBcdcHeader;
        std::vector<uint8_t> reply(kBcdcHeader + 1500);
        std::copy(bcdc, bcdc + kBcdcHeader, reply.begin());
        store_le32(&reply[8], load_le32(bcdc + 8) & 0xffff0000u);
        store_le32(&reply[12], 0);
        push(test_clock_us, kSdpcmControlChannel, reply);
        if (load_le32(bcdc) != kSetIovar) return;
        const auto *name = reinterpret_cast<const char *>(data);
        if (!std::strcmp(name, "join")) {
            ++joins;
            push_event(test_clock_us, kSetSsidEvent, kEventSuccess, {});
        }
        if (std::strcmp(name, "escan")) return;
        const auto *request = data + sizeof("escan");
        const uint16_t id = load_le16(request + 6);
        const unsigned listed = load_le32(request + kEscanV2Bytes - 4) & 0xffffu;
        scans.push_back(listed ? listed : kAllChannels);
        const uint64_t end = test_clock_us + scans.back() * channel_us;
        if (visible_from_scan && scans.size() >= visible_from_scan)
            push_scan_event(end, kEventPartial, id, network());
        push_scan_event(end, kEventSuccess, id, {});
    }
};

Firmware *firmware = nullptr;
unsigned registrations = 0;

} // namespace

namespace pectin::sdio {
Bcm2712Host::~Bcm2712Host() = default;
void Bcm2712Host::begin_firmware_probe() noexcept { firmware->deadline = test_clock_us + kTransportLimitUs; }
bool Dat1Interrupt::start() noexcept {
    if (registrations == kInterruptSlots) return false;
    ++registrations;
    registration_.registered = true;
    return rearm_after_drain();
}
bool Dat1Interrupt::rearm_after_drain() noexcept {
    filter_.armed = registration_.registered;
    return true;
}
bool Dat1Interrupt::wait(uint64_t deadline) noexcept {
    CHECK(filter_.armed);
    const uint64_t next = firmware->frames.empty() ? deadline : std::min(deadline, firmware->frames.front().at);
    test_clock_us = std::max(test_clock_us, next);
    if (next >= deadline) return false;
    filter_.armed = false;
    ++filter_.count;
    return true;
}
Dat1Interrupt::~Dat1Interrupt() = default;
} // namespace pectin::sdio

namespace pectin::wifi {
bool Backplane::read32(uint32_t address, uint32_t &value) noexcept {
    test_clock_us += 20;
    constexpr uint32_t status = 0x20, mailbox = 0x4c, frame_ready = 1u << 6, mailbox_ready = 1u << 7;
    auto &radio = *firmware;
    value = 0;
    if (address == status) value = (radio.ready() ? frame_ready : 0) | (radio.halt_report ? mailbox_ready : 0);
    if (address == mailbox && radio.halt_report) {
        value = 0x10;
        radio.halt_report = false;
    }
    return firmware->alive();
}

bool Backplane::write32(uint32_t, uint32_t) noexcept {
    test_clock_us += 20;
    return firmware->alive();
}

bool Backplane::fifo(sdio::Direction direction, uint8_t *data, uint32_t size) noexcept {
    test_clock_us += 50;
    if (!firmware->alive()) return false;
    auto &radio = *firmware;
    if (direction == sdio::Direction::Write) {
        radio.command(data);
        return true;
    }
    std::memset(data, 0, size);
    if (radio.read_offset >= radio.reading.size()) {
        if (!radio.ready()) return true;
        radio.reading = radio.frames.front().bytes;
        radio.frames.pop_front();
        radio.read_offset = 0;
    }
    const size_t count = std::min<size_t>(size, radio.reading.size() - radio.read_offset);
    std::memcpy(data, &radio.reading[radio.read_offset], count);
    radio.read_offset += size;
    return true;
}
} // namespace pectin::wifi

namespace {

struct Result {
    bool joined;
    bool transport_alive;
    std::vector<unsigned> scans;
    unsigned joins;
};

Result join(unsigned visible_from_scan, uint64_t channel_us, unsigned candidates) {
    Firmware radio;
    radio.visible_from_scan = visible_from_scan;
    radio.channel_us = channel_us;
    firmware = &radio;
    sdio::Bcm2712Host host;
    Backplane bus(host);
    ControlLink link(bus);
    host.begin_firmware_probe();
    (void)link.ready(0); // Allocates the buffers. The simulation has no ready mailbox.
    host.begin_firmware_probe();
    uint16_t channels[10];
    for (unsigned i = 0; i < candidates; ++i) channels[i] = static_cast<uint16_t>(kChannel100 + 4 * i);
    const uint8_t pmk[32]{};
    StationBss selected;
    const bool joined = link.join_native({kSsid, sizeof(kSsid)}, {}, kAnyBssid, selected, false, false,
                                         pmk, sizeof(pmk), false, nullptr, nullptr, nullptr, nullptr,
                                         channels, candidates);
    CHECK(!joined || same_bytes(selected.bssid, kBssid, sizeof(kBssid)));
    const bool alive = link.service();
    return {joined, alive, radio.scans, radio.joins};
}

void test_join_scans() {
    using Scans = std::vector<unsigned>;
    const auto first = join(1, 110000, 1);
    CHECK(first.joined && first.transport_alive && first.joins == 1 && first.scans == Scans({1}));
    const auto second = join(2, 110000, 1);
    CHECK(second.joined && second.scans == Scans({1, 1}));
    const auto full = join(3, 110000, 1);
    CHECK(full.joined && full.scans == Scans({1, 1, kAllChannels}));
}

void test_missing_network_keeps_transport() {
    for (const uint64_t channel_us : {80000u, 110000u, 160000u, 250000u}) {
        for (const unsigned candidates : {0u, 1u, 10u}) {
            const auto result = join(0, channel_us, candidates);
            CHECK(!result.joined && !result.joins && result.transport_alive);
            CHECK(std::count(result.scans.begin(), result.scans.end(), kAllChannels) == 1);
        }
    }
}

void test_hidden_network() {
    using Name = std::vector<uint8_t>;
    const auto chosen = [](void *, const ScanBss &bss) noexcept {
        return same_bytes(bss.bssid, kBssid, 6) ? 0u : UINT32_MAX;
    };
    const auto other = [](void *, const ScanBss &) noexcept { return UINT32_MAX; };
    const auto joins = [](const Name &name, ControlLink::CandidateRank rank) {
        Firmware radio;
        radio.visible_from_scan = 1;
        radio.name = name;
        firmware = &radio;
        sdio::Bcm2712Host host;
        Backplane bus(host);
        ControlLink link(bus);
        host.begin_firmware_probe();
        (void)link.ready(0);
        host.begin_firmware_probe();
        const uint8_t pmk[32]{};
        StationBss selected;
        Name reported;
        const auto report = [](void *context, const ScanBss &bss) {
            static_cast<Name *>(context)->assign(bss.ssid.bytes, bss.ssid.bytes + bss.ssid.count);
        };
        const bool joined = link.join_native({kSsid, sizeof(kSsid)}, {}, kAnyBssid, selected, false, false,
                                             pmk, sizeof(pmk), false, rank, nullptr, report, &reported,
                                             &kChannel100, 1);
        CHECK(!joined || reported == Name(kSsid, kSsid + sizeof(kSsid)));
        return joined;
    };
    CHECK(joins({}, chosen) && joins({0, 0, 0}, chosen));
    CHECK(!joins({}, other) && !joins({}, nullptr) && !joins({'P', 'i', '4'}, chosen));
}

void test_halt_seen_by_command() {
    Firmware radio;
    firmware = &radio;
    sdio::Bcm2712Host host;
    Backplane bus(host);
    ControlLink link(bus);
    host.begin_firmware_probe();
    (void)link.ready(0);
    host.begin_firmware_probe();
    CHECK(link.service());
    radio.halt_report = true;
    int16_t noise = 0;
    CHECK(!link.read_noise(noise) && !radio.halt_report);
    CHECK(!link.service());
}

struct Traffic {
    ControlLink *link;
    unsigned queued;
    unsigned sent = 0;
    unsigned received = 0;
    uint64_t last_sent_us = 0;
};

ControlLink::TxRing send_queued(void *context) noexcept {
    auto &traffic = *static_cast<Traffic *>(context);
    const uint8_t frame[1000]{};
    while (traffic.queued) {
        const auto result = traffic.link->send_data({frame, sizeof(frame)});
        if (result == ControlLink::Tx::Blocked) return ControlLink::TxRing::Retry;
        CHECK(result == ControlLink::Tx::Sent);
        --traffic.queued;
        ++traffic.sent;
        traffic.last_sent_us = test_clock_us;
    }
    return ControlLink::TxRing::Idle;
}

void test_data_during_scan() {
    Firmware radio;
    radio.visible_from_scan = 1;
    firmware = &radio;
    sdio::Bcm2712Host host;
    sdio::Dat1Interrupt irq(host);
    Backplane bus(host);
    ControlLink link(bus);
    host.begin_firmware_probe();
    (void)link.ready(0);
    host.begin_firmware_probe();
    Traffic traffic{&link, 200};
    const auto receive = [](void *context, ByteView) { ++static_cast<Traffic *>(context)->received; };
    CHECK(link.prepare_station(receive, nullptr, nullptr, &traffic));
    link.send_during_scans(send_queued);
    StationBss selected;
    CHECK(link.join_native({kSsid, sizeof(kSsid)}, {}, kAnyBssid, selected, false, true, nullptr, 0, false));
    CHECK(link.service() && link.station() == ControlLink::Station::Connected);

    CHECK(!traffic.sent);
    CHECK(irq.start());
    const uint64_t start = test_clock_us;
    CHECK(link.passive_scan(&irq));
    CHECK(!traffic.queued && radio.data_frames == 200 && traffic.received == 200);
    const uint64_t scan_us = kAllChannels * radio.channel_us;
    CHECK(traffic.last_sent_us - start < scan_us / 10 && test_clock_us - start >= scan_us);
}

void test_scans_share_one_interrupt() {
    Firmware radio;
    radio.channel_us = 1000;
    firmware = &radio;
    sdio::Bcm2712Host host;
    sdio::Dat1Interrupt irq(host);
    Backplane bus(host);
    ControlLink link(bus);
    host.begin_firmware_probe();
    (void)link.ready(0);
    registrations = 0;
    CHECK(irq.start());
    constexpr unsigned scans = 2 * kInterruptSlots;
    for (unsigned i = 0; i < scans; ++i) CHECK(link.passive_scan(&irq));
    CHECK(radio.scans.size() == scans && registrations == 1);
}

void test_priority_flow_control() {
    Firmware radio;
    radio.visible_from_scan = 1;
    firmware = &radio;
    sdio::Bcm2712Host host;
    Backplane bus(host);
    ControlLink link(bus);
    host.begin_firmware_probe();
    (void)link.ready(0);
    host.begin_firmware_probe();
    const auto receive = [](void *, ByteView) {};
    CHECK(link.prepare_station(receive, nullptr, nullptr, nullptr));
    StationBss selected;
    CHECK(link.join_native({kSsid, sizeof(kSsid)}, {}, kAnyBssid, selected, false, true, nullptr, 0, false));
    CHECK(link.service() && link.station() == ControlLink::Station::Connected);
    const uint8_t frame[100]{};
    CHECK(link.send_data({frame, sizeof(frame)}) == ControlLink::Tx::Sent && !radio.last_priority);
    CHECK(link.send_data({frame, sizeof(frame)}, AccessCategory::Video) == ControlLink::Tx::Sent);
    CHECK(radio.last_priority == 5);

    radio.flow = 1u << 2; // The firmware stops best effort.
    int16_t rssi = 0;
    (void)link.read_rssi(rssi); // Its answer carries the change.
    CHECK(link.send_data({frame, sizeof(frame)}) == ControlLink::Tx::Blocked);
    CHECK(link.blocked(AccessCategory::BestEffort) && !link.blocked(AccessCategory::Background));
    CHECK(link.send_data({frame, sizeof(frame)}, AccessCategory::Voice) == ControlLink::Tx::Sent);
    CHECK(radio.last_priority == 6);
}

} // namespace

int main() {
    test_join_scans();
    test_missing_network_keeps_transport();
    test_hidden_network();
    test_data_during_scan();
    test_scans_share_one_interrupt();
    test_priority_flow_control();
    test_halt_seen_by_command();
    std::puts("native Wi-Fi link tests passed");
}
