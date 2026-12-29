#include "transfer.hpp"
#include "bus.hpp"
#include "command.hpp"
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-sdhci/native/retry.hpp"
#include "../../crates/driver-sdhci/native/start.hpp"
#endif
#include <cstring>
#include <cassert>
#include <cstdio>

using namespace pectin::sdhci;

#ifdef PECTIN_CPP_REFERENCE
#define CHECK_SDHCI(...) static_assert(__VA_ARGS__)
#else
#define CHECK_SDHCI(...) assert(__VA_ARGS__)
#endif

struct Card {
    bus::Capabilities caps{31, 15};
    unsigned switched = 0, clocks = 0, tuning = 0, checks = 0;
    bool time = true, tuned = true, readable = true, selectable = true;
    bus::Capabilities capabilities() { return caps; }
#ifdef PECTIN_CPP_REFERENCE
    bool time_left(const char *) { return time; }
#else
    bool time_left(const char *stage) {
        return !strcmp(stage, "CMD2") || !strcmp(stage, "bus speed switch") || time;
    }
#endif
    bool select(bus::Mode m, unsigned limit) {
#ifdef PECTIN_CPP_REFERENCE
        assert(limit == (m == bus::high_speed ? 0 : caps.limit()));
#else
        // Check the callback independently of the Rust calculation that supplied it.
        const unsigned current = caps.current;
        const unsigned expected = current & 8 ? 3 : current & 4 ? 2 : current & 2 ? 1 : 0;
        assert(limit == (m == bus::high_speed ? 0 : expected));
#endif
        switched = switched * 10 + m;
        return selectable;
    }
    void control(bus::Mode m) { assert(switched % 10 == m); }
    bool clock(unsigned mhz) { ++clocks; return mhz > 0 && mhz <= 200; }
#ifdef PECTIN_CPP_REFERENCE
    void high_speed() {}
#else
    // Both prefix reads complete via PIO. The comparison supplies the
    // fixture's verification result once per mode, as in the reference.
    const RetryOps &retry_ops() const {
        static constexpr EngineOps engine{
            [](uint32_t, uint32_t) noexcept { return true; },
            [](uint32_t reg) noexcept -> uint32_t { return reg == command::interrupt ? 0x23 : 0; },
            [](uint32_t, uint32_t) noexcept {},
            [](uint32_t event, uint64_t, uint32_t) noexcept { return event; },
            [](uint64_t us) noexcept { return us; },
            [](uint64_t) noexcept { return true; },
            [](bool) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
            [](const RetryRequest *) noexcept { return Scatter{}; },
            [](uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t, uint32_t, uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
        };
        static constexpr RetryOps ops{
            [](const RetryRequest *) noexcept { return RetrySettings{0, false, false, true}; },
            &engine,
            [](const RetryRequest *) noexcept { return EngineRequest{0, 0, 4, 4, true, true, false, false}; },
            []() noexcept { return false; },
            [](const RetryRequest *) noexcept {},
            [](uint32_t) noexcept {},
            [](uint32_t) noexcept {},
            [](const RetryRequest *, bool) noexcept {},
            []() noexcept { return bus::Health{}; },
            [](bus::Health) noexcept {},
            []() noexcept { return CardKey{}; },
            [](unsigned) noexcept { return false; },
            [](bool) noexcept {},
            [](unsigned) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept { return true; },
            [](bool) noexcept {},
        };
        return ops;
    }
    uint64_t blocks() const { return 4; }
    alignas(4) uint8_t scratch[4096 + 2048]{};
    uint8_t *bounce() { return scratch; }
    const uint8_t *snapshot(uint32_t) { return scratch + 4096; }
    bool matches(const uint8_t *, uint32_t) { return verify(); }
    uint16_t hc2 = 0xffff, mode_control = 0;
    uint32_t hc1 = 0, argument = 0, index = 0;
    void wr32(unsigned offset, uint32_t value) {
        if (offset == command::argument) argument = value;
        if (offset == command::issue) index = value >> 24;
    }
    uint32_t rd32(unsigned) const { return index == 41 ? 0xc0000000u : 0u; }
    bool available(unsigned) const { return true; }
    void recover() {}
    void inhibited(unsigned) {}
    void busy_expired(unsigned) {}
    void receive(uint8_t *data, unsigned bytes) {
        memset(data, 0, bytes);
        if (index == 51 || index == 13) return;
        assert(index == 6 && bytes == 64);
        if (argument == 0x00ffffff) {
            data[13] = caps.access;
            data[7] = caps.current;
        } else {
            const auto mode = bus::Mode(argument & 15);
            data[16] = select(mode, (argument >> 12) & 15) ? uint8_t(mode) : 15;
        }
    }
    uint32_t poll(command::Event event, uint64_t, unsigned) {
        if (index == 19) {
            ++tuning;
            hc2 = (hc2 & ~0xc0) | (tuned ? 0x80 : 0);
        }
        return event;
    }
    uint64_t deadline(uint64_t us) const { return us; }
    bool expired(uint64_t) const { return false; }
    void log_capabilities(bus::Capabilities) {}
    void log_tuning(bus::Mode, unsigned, bus::Tuning, bool) {}
    uint16_t read_control2() const { return hc2; }
    void write_control2(uint16_t value) {
        control(bus::Mode(value & 7));
        hc2 = value;
    }
    uint32_t read_control1() const { return hc1; }
    void write_control1(uint32_t value) { hc1 = value; }
    uint32_t prepare_clock() {
        mode_control = hc2;
        return 200000000;
    }
    bool start_clock(uint32_t hz, uint32_t) { return hz == 400000 || clock(hz / 1000000); }
    ModeRequest request{};
    bus::Selection selected{};
#endif
    bool verify() { ++checks; return readable; }
    bool tune_and_verify(bus::Mode, unsigned) { ++tuning; return tuned && verify(); }
};

#ifndef PECTIN_CPP_REFERENCE
// Enter through the production initializer. Complete the identification
// commands and supply the fixture's voltage and speed at the bus switch.
// Run a single pass so an expired budget remains visible to the caller.
namespace pectin::sdhci::bus {
static Selection negotiate(::Card &card, bool low_voltage, int requested, unsigned speed_limit = 0) {
    static constexpr StartOps start{
        []() noexcept { return uint64_t{0}; },
        [](uint32_t) noexcept {},
        [](uint32_t) noexcept {},
        [](const PowerReport *) noexcept {},
        [](bool) noexcept {},
        []() noexcept { return true; },
        [](uint32_t) noexcept {},
        [](const uint32_t *) noexcept {},
        [](uint32_t) noexcept {},
        [](uint64_t, uint64_t) noexcept {},
        []() noexcept {},
        [](const uint8_t *, bool) noexcept {},
        [](uint8_t) noexcept {},
        []() noexcept { return true; },
        [](bool) noexcept { return true; },
        [](void *p) noexcept { return static_cast<::Card *>(p)->request; },
        [](void *p, Identification, Selection selected) noexcept { static_cast<::Card *>(p)->selected = selected; },
        [](bool) noexcept {},
        []() noexcept {},
        [](bool, uint64_t) noexcept {},
    };
    card.request = {requested, speed_limit, low_voltage};
    card.selected = {};
    const auto commands = command::callbacks(card);
    const auto tuner = make_tuner(card, commands);
    const auto port = make_card(card, tuner, card.retry_ops(), start);
    if (!pectin_sdhci_initialize(&port)) return {};
    return card.selected;
}
} // namespace pectin::sdhci::bus
#endif

static void speeds() {
    for (unsigned i = 0; i != 256; ++i) {
        Card c;
        c.caps = {uint8_t(i), uint8_t(i)};
#ifdef PECTIN_CPP_REFERENCE
        // The Rust sweep calls bus::limit directly in driver-sdhci/src/tests.rs.
        assert(c.caps.limit() == (i & 8 ? 3 : i & 4 ? 2 : i & 2 ? 1 : 0));
#endif
        auto r = bus::negotiate(c, true, 200);
        assert(r.mhz == (i & 8 ? 200 : i & 4 ? 100 : 50));
        assert(c.switched == (i & 8 ? 3 : i & 4 ? 2 : i & 16 ? 4 : 1));
#ifndef PECTIN_CPP_REFERENCE
        // Check the actual register writes from 0xffff before CMD19 updates HC2.
        assert(c.hc1 == 4);
        if (c.switched == bus::sdr104) assert(c.mode_control == 0xfffb);
        if (c.switched == bus::sdr50) assert(c.mode_control == 0xff7a);
#endif
    }
#ifdef PECTIN_CPP_REFERENCE
    CHECK_SDHCI(bus::host_control(0xffff, bus::sdr104) == 0xfffb);
    CHECK_SDHCI(bus::host_control(0xffff, bus::sdr50) == 0xff7a);
#endif
    Card c;
    c.tuned = false;
    assert(!strcmp(bus::negotiate(c, true, 200).name, "UHS-DDR50"));
    assert(c.switched == 324 && c.tuning == 2 && c.checks == 1 && c.clocks == 5);
    c = {};
    c.readable = false;
    assert(!strcmp(bus::negotiate(c, true, 200).name, "UHS-SDR25"));
    assert(c.switched == 3241 && c.tuning == 2 && c.checks == 3 && c.clocks == 6);
    c = {};
    c.time = false;
    assert(!bus::negotiate(c, true, 100).mhz && !c.switched);
    c.selectable = false;
    assert(bus::negotiate(c, false, 200).mhz == 25 && c.switched == 1);
    c = {};
    assert(bus::negotiate(c, true, 24).mhz == 24 && !c.switched);
    assert(bus::negotiate(c, false, 42).mhz == 42 && c.switched == 1);
}

// AppleSDXC's failure budget and speed steps, and the modes each step lands on.
static void step_down() {
#ifdef PECTIN_CPP_REFERENCE
    bus::Health h{};
    for (int i = 0; i < 3; ++i) h.record(false);
    assert(!h.too_fast());
    h.record(false);
    assert(h.too_fast());
    h = {};
    for (int i = 0; i < 96; ++i) h.record(true);
    for (int i = 0; i < 4; ++i) h.record(false);
    assert(h.commands == 100 && h.too_fast());
    for (int i = 0; i < 60; ++i) h.record(true);
    assert(h.commands == 160 && h.failures == 4 && !h.too_fast());
    h.record(false);
    h.record(false);
    assert(h.failures == 6 && !h.too_fast());
    for (int i = 0; i < 6; ++i) h.record(false);
    assert(h.failures > h.commands / 16 && h.too_fast());

    CHECK_SDHCI(bus::slower(200) == 100 && bus::slower(100) == 50 && bus::slower(50) == 25);
    CHECK_SDHCI(!bus::slower(25) && !bus::slower(0));
    Card c;
    assert(!strcmp(bus::negotiate(c, true, int(bus::slower(200))).name, "UHS-SDR50"));
    c = {};
    assert(!strcmp(bus::negotiate(c, true, int(bus::slower(100))).name, "UHS-DDR50"));
    c = {};
    const auto slowest = bus::negotiate(c, true, int(bus::slower(50)));
#else
    // The Rust counter and speed-step assertions run in driver-sdhci/src/tests.rs.
    // Exercise the resulting speed caps through the actual negotiation adapter.
    Card c;
    assert(!strcmp(bus::negotiate(c, true, 200, 100).name, "UHS-SDR50"));
    c = {};
    assert(!strcmp(bus::negotiate(c, true, 100, 50).name, "UHS-DDR50"));
    c = {};
    const auto slowest = bus::negotiate(c, true, 50, 25);
#endif
    assert(slowest.mhz == 25 && !c.switched);
}

#ifdef PECTIN_CPP_REFERENCE
static void clock_control() {
    CHECK_SDHCI(internal_clock(200000000, 0) == 0);
    CHECK_SDHCI(internal_clock(200000000, 200000000) == 1);
    CHECK_SDHCI(internal_clock(200000000, 400000) == 0xfa01);
    CHECK_SDHCI(internal_clock(250000000, 400000) == 0x3941);
    CHECK_SDHCI(internal_clock(250000000, 1) == 0xffc1);
    constexpr uint32_t base = 250000000;
    for (unsigned hz = 125000; hz < base; hz += 173) {
        const auto reg = internal_clock(base, hz);
        const auto div = (reg >> 8) | ((reg & 0xc0) << 2);
        assert(2ULL * div * hz >= base);
        assert(2ULL * (div - 1) * hz < base);
    }
}

static void capacities() {
    uint32_t words[4]{};
    const CardData card{words};
    // Assemble the 120-bit host response one bit at a time in card order.
    auto field = [&](unsigned bit, unsigned width, uint32_t value) {
        for (unsigned i = 0; i < width; i++) {
            const unsigned pos = bit + i - 8;
            const auto mask = 1u << (pos % 32);
            auto &w = words[pos / 32];
            w = ((value >> i) & 1) ? w | mask : w & ~mask;
        }
    };
    field(80, 4, 9);
    field(47, 3, 5);
    for (unsigned size = 0; size < 4096; ++size) {
        field(62, 12, size);
        assert(card.capacity() == 512ULL * 128 * (size + 1));
    }
    field(126, 2, 1);
    field(48, 22, 65535);
    assert(card.version() == 1 && card.capacity() == (32ULL << 30));
    field(48, 22, 0x3fffff);
    assert(card.capacity() == (2ULL << 40));
}

static void descriptors() {
    const Segment segments[] = {{0xffff8000, 131072}, {0, 0}, {0x112233445500, 8192}};
    Descriptor out[4]{};
    assert(describe(out, 4, segments, 3, 131584) == 3);
    assert(out[0].control == 0x21 && out[0].low == 0xffff8000 && !out[0].high);
    assert(out[1].control == 0x21 && out[1].low == 0x8000 && out[1].high == 1);
    assert(out[2].control == 0x02000023 && out[2].low == 0x33445500 && out[2].high == 0x1122);
    assert(!out[3].control);
    assert(describe(out, 1, segments, 3, 65536) == 1 && out[0].control == 0x23);
    assert(!describe(out, 1, segments, 3, 65537));
    assert(!describe(out, 4, segments, 3, 140000));
    assert(!describe(out, 4, segments, 3, 0));
}
struct CardProtocol {
    unsigned stop, result;
    unsigned polls{}, writes{}, resets{}, inhibits{}, reads{}, received{}, expired{};
    unsigned mask{}, last{}, request{};
    void wr32(unsigned offset, unsigned value) {
        ++writes;
        switch (offset) {
            case 4: assert(value == 0x17040 || value == 0x17008); break;
            case 8: assert(value == 0x1234); break;
            case 12: request = value; break;
            case 0x30: last = value; break;
            default: assert(false);
        }
    }
    unsigned rd32(unsigned offset) {
        assert(offset == 0x10 + 4*reads);
        return ++reads;
    }
    bool available(unsigned flags) {
        if (inhibits++) assert(flags == 2);
        else mask = flags;
        return stop != 0;
    }
    void recover() { ++resets; }
    void inhibited(unsigned) { assert(!stop); }
    void busy_expired(unsigned) { ++expired; }
    unsigned poll(unsigned event, uint64_t usec, unsigned spins) {
        ++polls;
        if (event == 1) {
            assert(spins == (request & 16 ? 0u : 256u));
            assert(usec == (request >> 24 ? 100000u : 10000u));
        } else {
            assert(!spins);
            const auto time = event == 32 ? 1000000u : request & 16 ? 100000u : 500000u;
            assert(usec == time);
        }
        return polls == stop ? result : event | 0x40;
    }
    void receive(uint8_t *data, unsigned count) {
        assert(data && (count == 64 || count == 8));
        received += count;
    }
};

static void card_commands() {
    for (unsigned index = 0; index < 64; ++index) {
        for (unsigned flags = 0; flags < 32; ++flags) {
            for (unsigned i = 0; i < 8; ++i) {
                unsigned stop = i / 2;
                CardProtocol card{stop, i & 1 ? 0x8003u : 0u};
                uint32_t reply[4]{};
                bool busy = (flags & 3) == 3;
                bool success = command::execute(card, card, {index,0x1234,flags}, reply, nullptr);
                assert(card.mask == (busy && index != 12 ? 3u : 1u));
                assert(success == (stop > (busy ? 2u : 1u)));
                if (stop) assert(card.request == ((index << 24) | (flags << 16)));
                else assert(!card.writes);
                assert(card.resets == (stop && !success));
                assert(card.expired == (busy && i == 4));
                assert(card.reads == (success ? 4u : 0u));
                assert(reply[3] == card.reads);
                if (card.resets && card.result) assert(card.last == card.result);
            }
        }
    }
    for (unsigned bytes = 8; bytes <= 64; bytes *= 8) {
        for (unsigned i = 0; i < 10; ++i) {
            unsigned stop = i / 2;
            CardProtocol card{stop, i & 1 ? 0x8023u : 0u};
            uint8_t data[64]{};
            assert(command::execute(card, card, command::read(6,0x1234,bytes), nullptr, data) == (stop > 3));
            assert(card.mask == 3 && card.received == (stop > 2 ? bytes : 0));
            assert(card.resets == (stop > 0 && stop <= 3));
            if (stop) assert(card.request == 0x063a0010);
        }
    }
}

#endif

int main() {
#ifdef PECTIN_CPP_REFERENCE
    // The Rust equivalents run directly in driver-sdhci/src/transfer/tests.rs.
    const auto single = transfer(9, 1, true, false, Transport::adma_counted);
    assert(single.command == 0x113a0011 && single.argument == 4608 && !single.auto_count);
    const auto write = transfer(5, 1, false, true, Transport::pio);
    assert(write.command == 0x183a0000 && write.argument == 5);
    const auto read = transfer(8, 1024, true, true, Transport::adma_counted);
    assert(read.command == 0x123a003b && read.size_count == 0x04007200 && read.auto_count == 1024);
    assert(transfer(3, 2, false, false, Transport::adma).command == 0x193a0027);
    assert(transfer(3, 2, true, false, Transport::pio).command == 0x123a0036);
    // Command phases run directly in driver-sdhci/src/command/tests.rs.
    card_commands();
#endif
    step_down();
#ifdef PECTIN_CPP_REFERENCE
    descriptors();
    capacities();
#endif
    speeds();
#ifdef PECTIN_CPP_REFERENCE
    // The Rust divisor sweep runs directly in driver-sdhci/src/transfer/tests.rs.
    clock_control();
#endif
    puts("PASS SDHCI command phases, capacity, bus selection, clock, ADMA2 descriptors and block commands");
}
