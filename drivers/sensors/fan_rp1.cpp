/* Raspberry Pi 5 cooling fan: FAN_PWM = RP1 GPIO45 = RP1 PWM1 channel 3.
 *
 * Register layout from Linux (raspberrypi/linux rpi-6.12.y):
 *  - drivers/pinctrl/pinctrl-rp1.c: io_bank @ RP1+0xd0000, sys_rio @ +0xe0000, pads @ +0xf0000; bank 2
 *    holds GPIO 34..53 at +0x8000 in each region (pads at +0x8004). Per pin: STATUS at j*8, CTRL at
 *    j*8+4 (FUNCSEL = bits 4:0; GPIO45: 0 = pwm1, 5 = SYS_RIO), pad at j*4 (bit 6 IE, bit 7 OD).
 *    RIO: OUT 0x0, OE 0x4, NOSYNC_IN 0x8, with atomic SET (+0x2000) and CLR (+0x3000) aliases.
 *  - drivers/pwm/pwm-rp1.c: PWM1 @ RP1+0x9c000. GLOBAL_CTRL 0x0 (bit n = channel n enable,
 *    bit 31 = SET_UPDATE), CHANNEL_CTRL(n) 0x14+n*16 (BIT8|BIT0 default mode, bit 3 = invert),
 *    RANGE(n) 0x18+n*16, DUTY(n) 0x20+n*16. Firmware RPM at +0x3c (rpm-offset in the Pi 5 DT).
 *  - drivers/clk/clk-rp1.c: clocks_main @ RP1+0x18000. CLK_PWM1_CTRL 0x84 (bit 11 ENABLE,
 *    AUXSRC bits 9:5; aux parent 2 = xosc 50 MHz), DIV_INT 0x88, DIV_FRAC 0x8c. rp1.dtsi assigns 50 MHz.
 *  - bcm2712-rpi-5-b.dts: pwms = <&rp1_pwm1 3 41566 PWM_POLARITY_INVERTED> (24 kHz, pin low = fan on),
 *    cooling-levels 0/75/125/175/250 at 50/60/67.5/75 C trips with 5 C hysteresis.
 */
#include "../../crates/driver-sensors/native/fan_policy.hpp"
#include "boot_device.hpp"
#include "platform.hpp"
#include "rp1.hpp"
#include "v3d_service.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"

namespace pectin::fan {

namespace {


inline constexpr uint32_t kFanPinIdx = 45u - 34u; /* GPIO45 within bank 2 */
inline constexpr uint32_t kFanBit = 1u << kFanPinIdx;

inline constexpr uint32_t kGpioCtrl = kFanPinIdx * 8u + 4u;
inline constexpr uint32_t kCtrlFuncselMask = 0x1Fu;
inline constexpr uint32_t kFuncselPwm1 = 0u;
inline constexpr uint32_t kFuncselSysRio = 5u;

inline constexpr uint32_t kRioOut = 0x00u;
inline constexpr uint32_t kRioOe = 0x04u;
inline constexpr uint32_t kRioNosyncIn = 0x08u;
inline constexpr uint32_t kRioSetAlias = 0x2000u;
inline constexpr uint32_t kRioClrAlias = 0x3000u;

inline constexpr uint32_t kPadReg = 0x04u + kFanPinIdx * 4u;
inline constexpr uint32_t kPadInputEnable = 1u << 6;
inline constexpr uint32_t kPadOutDisable = 1u << 7;

inline constexpr uint32_t kPwmChan = 3u;
inline constexpr uint32_t kPwmGlobalCtrl = 0x000u;
inline constexpr uint32_t kPwmChanCtrl = 0x014u + kPwmChan * 16u;
inline constexpr uint32_t kPwmRange = 0x018u + kPwmChan * 16u;
inline constexpr uint32_t kPwmDuty = 0x020u + kPwmChan * 16u;
inline constexpr uint32_t kPwmTach = 0x03cu;
inline constexpr uint32_t kPwmChanDefault = (1u << 8) | (1u << 0);
inline constexpr uint32_t kPwmInvert = 1u << 3;
inline constexpr uint32_t kPwmSetUpdate = 1u << 31;

inline constexpr uint32_t kClkPwm1Ctrl = 0x84u;
inline constexpr uint32_t kClkPwm1DivInt = 0x88u;
inline constexpr uint32_t kClkPwm1DivFrac = 0x8cu;
inline constexpr uint32_t kClkEnable = 1u << 11;
inline constexpr uint32_t kClkAuxSrcMask = 0x3E0u;
inline constexpr uint32_t kClkAuxSrcXosc = 2u << 5;

struct FanState {
    MmioRegion gpio, rio, pads, pwm, clk;
    Controller control;
    PollState polling;
    Program program;
    IOLock *lock;
};

FanState g_fan{};

void full_cooling() noexcept {
    g_fan.rio.wr32(kRioClrAlias + kRioOut, kFanBit);
    g_fan.rio.wr32(kRioSetAlias + kRioOe, kFanBit);
    const auto pad = g_fan.pads.rd32(kPadReg);
    g_fan.pads.wr32(kPadReg, (pad & ~kPadOutDisable) | kPadInputEnable);
    const auto ctrl = g_fan.gpio.rd32(kGpioCtrl);
    g_fan.gpio.wr32(kGpioCtrl, (ctrl & ~kCtrlFuncselMask) | kFuncselSysRio);
}

Board open_fan(const char *route, bool valid) noexcept {
    if (auto *pe = kpi_IOService_getPlatform()) {
        kpi_IORegistryEntry_setPropStr(pe, "Pi5FanRoute", route);
        kpi_IORegistryEntry_setPropBool(pe, "Pi5FanCurveValid", valid);
    }
    g_fan.lock = kpi_IOLockAlloc();
    return {rp1::base(), kHostPageSize - 1, g_fan.lock != nullptr};
}

bool connect_fan(const IoPages *gpio, const IoPages *rio, const IoPages *pads,
                 uint32_t bank, uint32_t aliases) noexcept {
    return g_fan.gpio.map_pages(*gpio, bank) && g_fan.rio.map_pages(*rio, aliases) &&
           g_fan.pads.map_pages(*pads, bank) &&
           g_fan.gpio.rd32(kGpioCtrl) != UINT32_MAX && g_fan.pads.rd32(kPadReg) != UINT32_MAX;
}

void set_ticks(uint32_t ticks) noexcept {
    g_fan.pwm.wr32(kPwmDuty, ticks);
    g_fan.pwm.wr32(kPwmGlobalCtrl, g_fan.pwm.rd32(kPwmGlobalCtrl) | kPwmSetUpdate);
}

/* Fraction (per mille) of samples in which the fan pad reads high. */
uint32_t sample_pad_high_permille() noexcept {
    constexpr uint32_t kSamples = 4000u;
    uint32_t high = 0u;
    for (uint32_t i = 0; i < kSamples; ++i) {
        if (g_fan.rio.rd32(kRioNosyncIn) & kFanBit) ++high;
        if ((i & 63u) == 63u) udelay(3u); /* spread the samples over many 41.6 us PWM periods */
    }
    return (high * 1000u) / kSamples;
}

// A failure before the electrical check has no valid permille reading.
uint32_t probe_pwm(const IoPages *pwm, const IoPages *clock, uint32_t bytes,
                   uint32_t range, uint32_t duty) noexcept {
    constexpr auto failed = UINT32_MAX;
    if (!g_fan.pwm.map_pages(*pwm, bytes) || !g_fan.clk.map_pages(*clock, bytes)) return failed;
    const auto global = g_fan.pwm.rd32(kPwmGlobalCtrl);
    const auto ctrl = g_fan.clk.rd32(kClkPwm1Ctrl);
    // Never reprogram the shared clock under another PWM channel.
    if ((global & 7u) || ctrl == UINT32_MAX) return failed;
    const auto source = (ctrl & ~(kClkEnable | kClkAuxSrcMask)) | kClkAuxSrcXosc;
    g_fan.clk.wr32(kClkPwm1Ctrl, ctrl & ~kClkEnable);
    udelay(10);
    g_fan.clk.wr32(kClkPwm1DivInt, 1);
    g_fan.clk.wr32(kClkPwm1DivFrac, 0);
    g_fan.clk.wr32(kClkPwm1Ctrl, source);
    udelay(10);
    g_fan.clk.wr32(kClkPwm1Ctrl, source | kClkEnable);
    udelay(10);

    // Check the electrical path briefly, without an RPM sweep.
    g_fan.pwm.wr32(kPwmChanCtrl, kPwmChanDefault | kPwmInvert);
    g_fan.pwm.wr32(kPwmRange, range);
    g_fan.pwm.wr32(kPwmDuty, duty);
    g_fan.pwm.wr32(kPwmGlobalCtrl, global | (1u << kPwmChan) | kPwmSetUpdate);
    auto gpio = g_fan.gpio.rd32(kGpioCtrl);
    g_fan.gpio.wr32(kGpioCtrl, (gpio & ~kCtrlFuncselMask) | kFuncselPwm1);
    udelay(2000);
    return sample_pad_high_permille();
}

void publish(const Controller &c) noexcept {
    auto *pe = kpi_IOService_getPlatform();
    if (!pe) return;
    pectin_fan_publish(&c, pe, kpi_IORegistryEntry_setPropBool, kpi_IORegistryEntry_setPropStr,
                       kpi_IORegistryEntry_setPropU64);
}

bool poll(bool initial = false) noexcept {
    Drive drive;
    const auto &cfg = bootdev::cooling();
    uint32_t temp = 0;
    const bool temp_ok = mbox::get_temperature(&temp);
    Controller copy;
    {
        platform::ScopedIoLock guard(g_fan.lock);
        auto &c = g_fan.control;
        const auto rpm = g_fan.program.tach ? g_fan.pwm.rd32(kPwmTach) : UINT32_MAX;
        const PollSample sample{temp, rpm, temp_ok, g_fan.program.pwm, initial};
        drive = pectin_fan_poll(&g_fan.polling, &c, &cfg, sample);
        if (drive.write) set_ticks(drive.ticks);
        copy = c;
    }
    publish(copy);
    return drive.stats;
}

void fan_thread(void *) {
    for (;;) {
        kpi_IOSleep(g_fan.program.period_ms);
        if (poll()) v3d_svc::update_perf_stats();
    }
}

} // namespace

bool init() noexcept {
    const auto &cfg = bootdev::cooling();
    uint32_t mode = 3;
    kpi_PE_parse_boot_argn("pi5_fan", &mode, sizeof(mode));
    auto &c = g_fan.control;
    g_fan.program = pectin_fan_start(&c, &cfg, mode, open_fan, connect_fan, full_cooling, probe_pwm);
    if (!g_fan.lock) return false;
    poll(true);
    // The worker can borrow the entire controller once it starts.
    const bool active = c.state.active;
    if (!kpi_IOCreateThread(fan_thread,nullptr)) {
        if (active) {
            full_cooling();
            pectin_fan_worker_failed(&c, &g_fan.program);
            publish(c);
        }
        return false;
    }
    return active;
}

void query_telemetry(Telemetry &out) noexcept {
    platform::ScopedIoLock guard(g_fan.lock);
    out = g_fan.control.state;
}

Result request(void *client, bool mode, uint32_t value) noexcept {
    platform::ScopedIoLock guard(g_fan.lock);
    if (!g_fan.program.pwm) return Result::Unavailable;
    return g_fan.control.request(client,mode,value,kpi_kauth_getuid() == 0);
}

void release(void *client) noexcept {
    // Without a lock PWM control never starts and no client can own it.
    if (!g_fan.lock) return;
    platform::ScopedIoLock guard(g_fan.lock);
    g_fan.control.release(client);
}

} // namespace pectin::fan
