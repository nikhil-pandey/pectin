#include "act_led.hpp"
#include "aon_gpio.hpp"
#include "boot_device.hpp"
#include "led_tree.hpp"

namespace pectin::led {
namespace {

MmioRegion bank;
uint32_t mask;
bool active_low;
bool follows_sd;

void drive(bool lit) noexcept {
    aon_gpio::modify(bank, aon_gpio::kData, mask, lit != active_low ? mask : 0u);
}

// The Pi's timer default: 500 ms on, 500 ms off.
void timer(void *) noexcept {
    for (;;) {
        drive(true);
        kpi_IOSleep(500);
        drive(false);
        kpi_IOSleep(500);
    }
}

// The Pi's heartbeat: two 70 ms beats per period, which shortens from
// 1260 ms at idle towards 300 ms as the one-minute load average rises.
#ifdef PECTIN_RUST_BOARD
Heartbeat heartbeat_timing() noexcept {
#else
uint32_t heartbeat_ms() noexcept {
#endif
    struct {
        uint32_t ldavg[3];
        long fscale;
    } load{};
    size_t size = sizeof load;
    const bool ok = !kpi_kernel_sysctlbyname("vm.loadavg", &load, &size, nullptr, 0) && size == sizeof load;
#ifdef PECTIN_RUST_BOARD
    return pectin_led_heartbeat(load.ldavg[0], ok ? load.fscale : 0);
#else
    if (!ok || load.fscale <= 0) return 1260;
    const uint64_t scale = static_cast<uint64_t>(load.fscale);
    return 300 + static_cast<uint32_t>(6720 * scale / (5ull * load.ldavg[0] + 7 * scale));
#endif
}

void heartbeat(void *) noexcept {
    for (;;) {
#ifdef PECTIN_RUST_BOARD
        const auto [beat, short_pause, long_pause] = heartbeat_timing();
#else
        const uint32_t period = heartbeat_ms();
        const uint32_t beat = 70, short_pause = period / 4 - beat, long_pause = period - period / 4 - beat;
#endif
        drive(true);
        kpi_IOSleep(beat);
        drive(false);
        kpi_IOSleep(short_pause);
        drive(true);
        kpi_IOSleep(beat);
        drive(false);
        kpi_IOSleep(long_pause);
    }
}

} // namespace

bool start() noexcept {
    const auto &c = bootdev::activity_led();
    if (!c.valid || !aon_gpio::init() || !bank.map(aon_gpio::kPhys, 0x40)) return false;
    mask = 1u << c.pin;
    active_low = c.active_low;
    // The firmware drives ACT while it boots. Leave a pin it gave up alone.
    if (bank.rd32(aon_gpio::kIoDir) & mask) {
        klog("[pectin:led] ACT pin %u is not an output, leaving it alone\n", c.pin);
        return false;
    }
#ifdef PECTIN_RUST_BOARD
    drive(pectin_led_initial(c.start, active_low, (bank.rd32(aon_gpio::kData) & mask) != 0));
#else
    const bool lit = ((bank.rd32(aon_gpio::kData) & mask) != 0) != active_low;
    drive(c.start == Start::on || (c.start == Start::keep && lit));
#endif
    switch (c.trigger) {
    case Trigger::on: drive(true); break;
    case Trigger::sd: __atomic_store_n(&follows_sd, true, __ATOMIC_RELEASE); break;
    case Trigger::timer:
        if (!kpi_IOCreateThread(timer, nullptr)) return false;
        break;
    case Trigger::heartbeat:
        if (!kpi_IOCreateThread(heartbeat, nullptr)) return false;
        break;
    case Trigger::other: klog("[pectin:led] ACT trigger not supported, keeping its default state\n"); break;
    case Trigger::none: break;
    }
    return true;
}

void sd_request(bool active) noexcept {
    if (__atomic_load_n(&follows_sd, __ATOMIC_ACQUIRE)) drive(active);
}

} // namespace pectin::led
