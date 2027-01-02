#include "sdhci_fixture.hpp"

using namespace pectin::sdhci;
using pectin::sdhci::fixture::Card;

// Enter through the production initializer. Complete the identification
// commands and supply the fixture's voltage and speed at the bus switch.
// Run a single pass so an expired budget remains visible to the caller.
namespace pectin::sdhci::bus {
static Selection negotiate(fixture::Card &card, bool low_voltage, int requested, unsigned speed_limit = 0) {
    card.request = {requested, speed_limit, low_voltage};
    card.selected = {};
    const auto commands = command::callbacks(card);
    const auto tuner = make_tuner(card, commands);
    const auto port = make_card(card, tuner, card.retry_ops(), fixture::start);
    if (!pectin_sdhci_initialize(&port)) return {};
    return card.selected;
}
} // namespace pectin::sdhci::bus

static void speeds() {
    for (unsigned i = 0; i != 256; ++i) {
        Card c;
        c.caps = {uint8_t(i), uint8_t(i)};
        auto r = bus::negotiate(c, true, 200);
        assert(r.mhz == (i & 8 ? 200 : i & 4 ? 100 : 50));
        assert(c.switched == (i & 8 ? 3 : i & 4 ? 2 : i & 16 ? 4 : 1));
        // Check the actual register writes from 0xffff before CMD19 updates HC2.
        assert(c.hc1 == 4);
        if (c.switched == bus::sdr104) assert(c.mode_control == 0xfffb);
        if (c.switched == bus::sdr50) assert(c.mode_control == 0xff7a);
    }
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

// Exercise each speed cap through the native initialization callbacks.
static void step_down() {
    Card c;
    assert(!strcmp(bus::negotiate(c, true, 200, 100).name, "UHS-SDR50"));
    c = {};
    assert(!strcmp(bus::negotiate(c, true, 100, 50).name, "UHS-DDR50"));
    c = {};
    const auto slowest = bus::negotiate(c, true, 50, 25);
    assert(slowest.mhz == 25 && !c.switched);
}

int main() {
    step_down();
    speeds();
}
