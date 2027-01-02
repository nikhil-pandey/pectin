#include "sdio_bcm2712.hpp"
#include "backplane.hpp"

#include <array>
#include <cstdio>
#include <cstdlib>
#include <vector>

// Runs the real host driver against a simulated BCM2712 SDIO2 controller and CYW43455.
namespace {

using namespace pectin;
using namespace pectin::sdio;
using namespace pectin::wifi;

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

// Only the native interface takes an output reference. A truncated MANFID
// must leave the previous block size intact while reporting the CIS pointer.
void cis_output() {
    unsigned index = 0;
    const Discovery probe{
        &index,
        [](void *context, uint32_t argument, uint32_t *response) noexcept {
            auto &index = *static_cast<unsigned *>(context);
            const uint32_t address = (argument >> 9) & 0x1ffffu;
            CHECK(argument == (address << 9));
            if (index < 3) {
                CHECK(address == 9u + index);
                *response = index++ == 0 ? 1 : 0;
                return true;
            }
            constexpr uint8_t bytes[]{0x20, 4, 0, 0};
            if (!address || address > sizeof(bytes)) return false;
            *response = bytes[address - 1];
            return true;
        },
        [](void *, const Transfer *, uint8_t *) noexcept -> bool { std::abort(); },
    };
    uint32_t address = UINT32_MAX;
    CisInfo info{};
    info.block_size = 75;
    CHECK(!pectin_wifi_cis(&probe, 0, &address, &info));
    CHECK(address == 1);
    CHECK(info.block_size == 75);
}

// Reconstruct each EROM word address from the actual window writes and
// four-byte CMD53, without consulting the driver's cached window.
template <typename Reader>
bool read_wlan_cores(Reader read, uint32_t erom, WlanCores &out) {
    struct Card {
        Reader &read;
        uint32_t window, next;
        unsigned index;
    } card{read, 0, erom, 0};
    const Discovery probe{
        &card,
        [](void *context, uint32_t arg, uint32_t *) noexcept {
            auto &card = *static_cast<Card *>(context);
            CHECK(card.index < 3);
            CHECK((arg & ~0xffu) == (0x90000000u | ((0x1000au + card.index) << 9)));
            card.window |= (arg & 0xffu) << (8u + 8u * card.index++);
            return true;
        },
        [](void *context, const Transfer *plan, uint8_t *bytes) noexcept {
            auto &card = *static_cast<Card *>(context);
            CHECK(card.index == 3);
            CHECK(plan->blocks == 1 && plan->block_size == 4 && plan->mode == 0x10);
            const uint32_t offset = (plan->argument >> 9) & 0x7fffu;
            CHECK(plan->argument == (0x14000004u | ((0x8000u | offset) << 9)));
            const uint32_t address = card.window | offset;
            CHECK(address == card.next);
            card.next += 4;
            uint32_t word = 0;
            if (!card.read(address, word)) return false;
            for (unsigned i = 0; i < 4; ++i) bytes[i] = static_cast<uint8_t>(word >> (8u * i));
            return true;
        },
    };
    uint32_t window = UINT32_MAX;
    return discover_cores(probe, window, erom, out);
}

void backplane_output() {
    constexpr uint32_t erom = 0x18100000;
    std::array<uint32_t, 18> rom{
        0x00083e01, 0x0a000001, 3, 0x18002005, 0x181020c5, // CR4, master wrapper
        0x00082901, 0x18000001, 0x18004005, 0x18104085,     // SDIO, slave wrapper
        0x00081201, 0x15000001, 3, 0x18001005, 0x181010c5, // D11, master wrapper
        0x1800503d, 0xf, 0x1000, 0xf,                       // skip 64-bit address and explicit size
    };
    WlanCores cores{};
    auto read = [&](uint32_t address, uint32_t &word) {
        const uint32_t index = (address - erom) / 4u;
        if (index >= rom.size()) return false;
        word = rom[index];
        return true;
    };
    CHECK(read_wlan_cores(read, erom, cores));
    CHECK(cores.arm_cr4.registers == 0x18002000 && cores.arm_cr4.wrapper == 0x18102000 &&
          cores.arm_cr4.revision == 10);
    CHECK(cores.sdio.registers == 0x18004000 && cores.sdio.wrapper == 0x18104000 && cores.sdio.revision == 24);

    CHECK(cores.d11_count == 1 && cores.d11[0].wrapper == 0x18101000 && cores.d11[0].revision == 21);

    // The C++ owner publishes its scratch record only after the complete EROM.
    rom[8] = 0x19004085;
    CHECK(!read_wlan_cores(read, erom, cores));
    CHECK(cores.sdio.wrapper == 0x18104000);
}

} // namespace

int main() {
    cis_output();
    backplane_output();
    test_link([](Board &) {}, true, 0, 1, false); // Already at 1.8 V.
    test_link([](Board &board) { board.asks_for_switch = true; }, true, 1, 1, true);
    test_link([](Board &board) { board.asks_for_switch = true; board.holds_dat0 = false; }, false, 1, 2, false);
    test_link([](Board &board) { board.asks_for_switch = true; board.switch_works = false; }, false, 1, 2, false);
    test_link([](Board &board) { board.uhs = 3; }, false, 0, 1, false);
    test_link([](Board &board) { board.cccr_revision = 0x32; }, false, 0, 1, false);
    std::puts("PASS: SDIO DDR50, 1.8 V switch, and high speed after a failed switch");
}
