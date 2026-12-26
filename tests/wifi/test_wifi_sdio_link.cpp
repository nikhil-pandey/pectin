#include "sdio_bcm2712.hpp"

#include <cstdio>
#include <cstdlib>
#include <vector>

// Runs the real host driver against a simulated BCM2712 SDIO2 controller and CYW43455.
namespace {

using namespace pectin;
using namespace pectin::sdio;

#define CHECK(condition) do { \
    if (!(condition)) { \
        std::fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); \
        std::abort(); \
    } \
} while (false)

constexpr uint64_t kController = 0x1001100000ULL, kGpioData = 0x107d508504ULL;
constexpr uint32_t kWlOn = 1u << 28, kDat0 = 1u << 20, kS18 = 1u << 24;

struct Board final : TestDevice {
    // What the card can do.
    bool asks_for_switch = false;
    bool holds_dat0 = true;    // Reacts to CMD11.
    bool switch_works = true;  // Releases DAT0 at the new level.
    uint8_t cccr_revision = 0x43, uhs = 4;

    // Controller and card state.
    std::vector<uint8_t> host = std::vector<uint8_t>(0x600);
    uint8_t cccr[0x120]{};
    uint8_t cis[0x200]{};
    uint32_t gpio = 0, status = 0;
    bool powered = false, dat0_high = true, card_1v8 = false, stuck = false;
    unsigned power_ups = 0, switches = 0;
    bool offered_switch = false;

    uint32_t load(uint32_t at, unsigned bytes) const {
        uint32_t value = 0;
        for (unsigned i = 0; i < bytes; ++i) value |= static_cast<uint32_t>(host[at + i]) << (8 * i);
        return value;
    }
    void store(uint32_t at, unsigned bytes, uint32_t value) {
        for (unsigned i = 0; i < bytes; ++i) host[at + i] = static_cast<uint8_t>(value >> (8 * i));
    }
    unsigned uhs_mode() const { return load(0x3e, 2) & 7u; }
    bool signaling_1v8() const { return load(0x3e, 2) & 8u; }
    bool clock_on() const { return load(0x2c, 2) & 4u; }

    void power_up() {
        ++power_ups;
        dat0_high = true;
        card_1v8 = stuck = false;
        cccr[0x00] = cccr_revision;
        cccr[0x02] = cccr[0x03] = cccr[0x07] = 0;
        cccr[0x13] = 1; // High speed supported.
        cccr[0x14] = uhs;
        // The CIS pointers of functions 0 to 2 all lead to one list.
        for (const unsigned pointer : {0x09u, 0x109u}) cccr[pointer + 1] = 0x10;
        const uint8_t list[]{0x20, 4, 0xd0, 0x02, 0x45, 0x43, 0x22, 4, 0, 0x00, 0x02, 0, 0xff};
        for (unsigned i = 0; i < sizeof(list); ++i) cis[i] = list[i];
    }

    uint8_t function_register(uint32_t address) const {
        if (address >= 0x1000 && address < 0x1000 + sizeof(cis)) return cis[address - 0x1000];
        // Function 1 and 2 lists: block size 512 in their function extension.
        if (address >= 0x2000 && address < 0x2040) {
            const uint32_t at = address - 0x2000;
            if (at == 0) return 0x22;
            if (at == 1) return 28;
            if (at == 2) return 1;
            if (at == 2 + 13) return 2;
            return at == 30 ? 0xff : 0;
        }
        if (address == 0x10a || address == 0x20a) return 0x20;
        return address < sizeof(cccr) ? cccr[address] : 0;
    }

    void command(uint32_t word) {
        const unsigned index = (word >> 24) & 0x3fu;
        const uint32_t argument = load(0x08, 4);
        if (!powered || stuck || !clock_on() || card_1v8 != signaling_1v8()) {
            status |= 1u << 16; // Command timeout.
            return;
        }
        uint32_t response = 0;
        if (index == 5) {
            offered_switch = argument & kS18;
            response = 0xb0ffff00u | (offered_switch && asks_for_switch ? kS18 : 0);
        } else if (index == 11) {
            CHECK(offered_switch && asks_for_switch && !argument);
            ++switches;
            stuck = true; // Ends when the switch is complete.
            if (holds_dat0) dat0_high = false;
        } else if (index == 3) {
            response = 0x00010000u;
        } else if (index == 52) {
            const uint32_t address = (argument >> 9) & 0x1ffffu;
            if (argument >> 31) {
                const auto value = static_cast<uint8_t>(argument);
                if (address == 0x13) CHECK(load(0x2c, 2) >> 8 == 250u); // Still at 400 kHz.
                if (address < sizeof(cccr)) cccr[address] = value;
                if (address == 0x02) cccr[0x03] = value;
                response = value;
            } else {
                response = function_register(address);
            }
        }
        store(0x10, 4, response);
        status |= 1u;
        if (index == 7) status |= 2u;
    }

    uint32_t read(uint64_t address, unsigned bytes) override {
        if (address == kGpioData) return gpio;
        if (address < kController || address >= kController + host.size()) return 0;
        const auto at = static_cast<uint32_t>(address - kController);
        if (at == 0x24) return dat0_high ? kDat0 : 0;
        if (at == 0x30) return status;
        if (at == 0x40) return 1u << 21;
        return load(at, bytes);
    }

    void write(uint64_t address, unsigned bytes, uint32_t value) override {
        if (address == kGpioData) {
            const bool on = value & kWlOn;
            if (on && !powered) power_up();
            gpio = value;
            powered = on;
            return;
        }
        if (address < kController || address >= kController + host.size()) return;
        const auto at = static_cast<uint32_t>(address - kController);
        if (at == 0x30) {
            status &= ~value;
            return;
        }
        if (at == 0x3e) CHECK(!clock_on() || (value & 7u) == uhs_mode()); // Timing changes need a stopped clock.
        if (at == 0x2c) {
            const bool was_on = clock_on();
            if (value & 1u << 24) store(0x3e, 2, 0);
            store(at, bytes, (value & 0x00ffffffu) | (value & 1u ? 2u : 0)); // Resets end at once.
            if (!was_on && clock_on() && stuck && !dat0_high && signaling_1v8() && switch_works) {
                dat0_high = card_1v8 = true;
                stuck = false;
            }
            return;
        }
        store(at, bytes, value);
        if (at == 0x0c) command(value);
    }
};

void check_link(const Board &board, bool ddr50) {
    CHECK(board.uhs_mode() == (ddr50 ? 4u : 1u));
    CHECK((board.cccr[0x13] & 0x0eu) == (ddr50 ? 8u : 2u) && (board.cccr[0x07] & 3u) == 2u);
    CHECK((board.load(0x28, 2) & 6u) == 6u && board.clock_on());
    CHECK(board.load(0x2c, 2) >> 8 == 2u); // 200 MHz / (2 * 2)
}

void test_link(void (*prepare)(Board &), bool ddr50, unsigned switches, unsigned power_ups, bool level_1v8) {
    Board board;
    prepare(board);
    test_device = &board;
    test_clock_us = 0;
    {
        Bcm2712Host host;
        CHECK(host.initialize(false));
        CHECK(host.wlan_device_id() == 0x4345);
        check_link(board, ddr50);
        CHECK(board.switches == switches && board.power_ups == power_ups);
        CHECK(board.signaling_1v8() == level_1v8);
        CHECK(test_clock_us < 1000000);

        // A restart after a firmware crash brings the link back at the same speed.
        CHECK(host.restart());
        check_link(board, ddr50);
        CHECK(board.power_ups == power_ups + 1 && board.signaling_1v8() == level_1v8);
    }
    test_device = nullptr;
}

} // namespace

int main() {
    test_link([](Board &) {}, true, 0, 1, false); // Already at 1.8 V.
    test_link([](Board &board) { board.asks_for_switch = true; }, true, 1, 1, true);
    test_link([](Board &board) { board.asks_for_switch = true; board.holds_dat0 = false; }, false, 1, 2, false);
    test_link([](Board &board) { board.asks_for_switch = true; board.switch_works = false; }, false, 1, 2, false);
    test_link([](Board &board) { board.uhs = 3; }, false, 0, 1, false);
    test_link([](Board &board) { board.cccr_revision = 0x32; }, false, 0, 1, false);
    std::puts("PASS: SDIO DDR50, 1.8 V switch, and high speed after a failed switch");
}
