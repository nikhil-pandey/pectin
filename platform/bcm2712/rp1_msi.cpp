#include "header_config.hpp"
#include "platform.hpp"
#include "rp1_endpoint.hpp"
#include "rp1_msi.hpp"

namespace pectin::rp1::msi {
namespace {
constexpr uint64_t spiRelaySet = 0x77770008;
constinit MmioRegion bridge, table, mip;
unsigned count;
uint64_t active;
uint64_t window;
} // namespace

bool prepare(uint64_t base) {
    auto *lock = configuration_lock();
    if (!base || !lock) return false;
    platform::ScopedIoLock held(lock);
    if (count) return window == base;
    MmioRegion host;
    if (!host.map(platform::kPcie2RcBase, 0x10000)) return false;
    const auto rc = registers(host), routes = registers(table), source = registers(bridge);
    const auto entries = pectin_rp1_prepare(&rc, &routes, &source, base, header::source(5), kHostPageSize - 1,
        [](const IoPages *msix, const IoPages *apbs, const IoPages *controller,
           uint32_t bankSize, uint32_t mipSize) noexcept {
            return table.map_pages(*msix, bankSize) && bridge.map_pages(*apbs, bankSize) &&
                   mip.map_pages(*controller, mipSize);
        });
    if (!entries) return false;
    window = base;
    count = entries;
    return true;
}

bool route(unsigned line, unsigned vector, Trigger trigger, unsigned lines) {
    auto *lock = configuration_lock();
    if (!lock) return false;
    platform::ScopedIoLock held(lock);
    const auto next = pectin_rp1_claim(active, count, line, vector);
    if (!next) return false;
    const auto relay = [vector](bool enabled) {
        register uint64_t call __asm__("x0") = spiRelaySet;
        register uint64_t id __asm__("x1") = intid(vector);
        register uint64_t on __asm__("x2") = enabled;
        __asm__ volatile("hvc #0" : "+r"(call) : "r"(id), "r"(on) : "memory");
        return call == 0;
    };
    if (!relay(true)) return false;
    if (!program(table, bridge, mip, count, line, vector, trigger, lines)) {
        relay(false);
        return false;
    }
    active = next;
    return true;
}

void acknowledge(unsigned line) { bridge.wr32(apbs::set + apbs::config(line), apbs::iack); }
} // namespace pectin::rp1::msi
