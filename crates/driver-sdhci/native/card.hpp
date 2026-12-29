#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci {

struct Attempt {
    bool adma, retune;
};

struct TransferPlan {
    Attempt attempts[3];
    bool stop;
};

struct CardKey {
    uint32_t cid[4];
    uint64_t blocks;
};

enum class Recovery : uint8_t { Retry, Recovered, Offline };
enum class CardDetect : uint8_t { Absent, Present, Unknown };

struct Detection {
    CardDetect gpio, observed, effective;
};

struct PowerRequest {
    uint32_t argument;
    bool v2;
};

struct PowerStatus {
    bool ready, no_response, high_capacity, switch_1v8;
};

static_assert(sizeof(Attempt) == 2 && alignof(Attempt) == 1);
static_assert(offsetof(Attempt, adma) == 0 && offsetof(Attempt, retune) == 1);
static_assert(sizeof(TransferPlan) == 7 && alignof(TransferPlan) == 1);
static_assert(offsetof(TransferPlan, attempts) == 0 && offsetof(TransferPlan, stop) == 6);
static_assert(sizeof(CardDetect) == 1 && sizeof(Recovery) == 1);
static_assert(sizeof(Detection) == 3 && alignof(Detection) == 1);
static_assert(offsetof(Detection, gpio) == 0 && offsetof(Detection, observed) == 1);
static_assert(offsetof(Detection, effective) == 2);
static_assert(sizeof(PowerRequest) == 8 && alignof(PowerRequest) == 4);
static_assert(offsetof(PowerRequest, argument) == 0 && offsetof(PowerRequest, v2) == 4);
static_assert(sizeof(PowerStatus) == 4 && alignof(PowerStatus) == 1);
static_assert(offsetof(PowerStatus, ready) == 0 && offsetof(PowerStatus, no_response) == 1);
static_assert(offsetof(PowerStatus, high_capacity) == 2 && offsetof(PowerStatus, switch_1v8) == 3);
static_assert(sizeof(CardKey) == 24 && alignof(CardKey) == 8);
static_assert(offsetof(CardKey, cid) == 0 && offsetof(CardKey, blocks) == 16);

extern "C" TransferPlan pectin_sdhci_attempts(bool can_adma, uint32_t blocks, bool low_voltage, uint32_t mhz) noexcept;
extern "C" Recovery pectin_sdhci_recover(uint32_t attempt, bool initialized, CardKey original, CardKey current) noexcept;
extern "C" Detection pectin_sdhci_detect(bool input, bool any_high, bool all_high, bool pulled_up,
                                        uint32_t present_state, bool enabled) noexcept;
extern "C" PowerRequest pectin_sdhci_power_request(bool cmd8_ok, uint32_t echo, bool allow_1v8) noexcept;
extern "C" PowerStatus pectin_sdhci_power_status(uint32_t ocr, bool v2, bool allow_1v8, uint32_t attempts,
                                                uint32_t cmd55_failures) noexcept;

} // namespace pectin::sdhci
