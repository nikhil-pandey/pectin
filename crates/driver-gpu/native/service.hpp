#pragma once
#include "../../../drivers/gpu/v3d71_hw.hpp"
#include "vma2_kpi.hpp"

namespace pectin::v3d_svc {

struct ClientInit {
    task_t task;
    void *security;
    uint32_t kind;
    OSDictionary *properties;
    IOLock *lock;
    void *clients;
};

static_assert(sizeof(ClientInit) == 48 && alignof(ClientInit) == 8);
static_assert(offsetof(ClientInit, task) == 0 && offsetof(ClientInit, security) == 8);
static_assert(offsetof(ClientInit, kind) == 16 && offsetof(ClientInit, properties) == 24);
static_assert(offsetof(ClientInit, lock) == 32 && offsetof(ClientInit, clients) == 40);

enum class Claim : uint8_t { Build, Published, Unavailable };
extern "C" {
bool pectin_gpu_prepare_service(uint64_t **, const uint64_t *, uint32_t, void (*)(uint64_t *)) noexcept;
IOService *pectin_gpu_create_service(const OSMetaClass *, const uint64_t *, size_t,
                                      void (*)(void *, const OSMetaClass *)) noexcept;
bool pectin_gpu_initialize_client(void *, const ClientInit *) noexcept;
IOReturn pectin_gpu_open_client(const OSMetaClass *, const uint64_t *, void *, IOUserClient **,
                               const ClientInit *) noexcept;
Claim pectin_gpu_claim_service() noexcept;
void pectin_gpu_finish_service(IOService *) noexcept;
IOService *pectin_gpu_current_service() noexcept;
}

namespace layout {
// The Rust diagnostic cases emit the complete word arrays. Keep verifying
// the native TFU and CSD wire layouts against those offsets.
static_assert(offsetof(PectinTfuJob, icfg) == 0 && offsetof(PectinTfuJob, iia) == 4);
static_assert(offsetof(PectinTfuJob, iis) == 8 && offsetof(PectinTfuJob, ica) == 12);
static_assert(offsetof(PectinTfuJob, iua) == 16 && offsetof(PectinTfuJob, ioa) == 20);
static_assert(offsetof(PectinTfuJob, ios) == 24 && offsetof(PectinTfuJob, ioc) == 28);
static_assert(offsetof(PectinTfuJob, coef) == 32 && sizeof(PectinTfuJob) == 48);
static_assert(offsetof(PectinCsdJob, cfg) == 0 && offsetof(PectinCsdJob, cfg7) == 28 && sizeof(PectinCsdJob) == 32);

// The hardware driver still checks membership when authorizing a buffer
// and recording TFU presents. Preserve its exact address boundaries.
namespace {
using pectin::v3d::DisplayMapping;
constexpr DisplayMapping empty{};
constexpr DisplayMapping front{1, {1, 0xffffe000, 4096}};
constexpr DisplayMapping back{2, {2, 0xffffe000, 8192}};
constexpr DisplayMapping larger{1, {4, 0xffffe000, 8192}};
constexpr DisplayMapping replaced{3, {5, 0xffffe000, 4096}};
static_assert(!empty.owns(0) && !empty.contains(0));
static_assert(front.contains(0xffffe000) && front.contains(0xffffefff));
static_assert(!front.contains(0xffffdfff) && !front.contains(0xfffff000));
static_assert(back.contains(0xffffffff) && front.owns(1));
static_assert(larger.owns(4) && !larger.owns(1));
static_assert(replaced.owns(5) && back.owns(2));
}

// The Rust reply cases use independent numeric engine and Darwin values.
using Result = v3d::V2Result;
static_assert(uint32_t(Result::kOk) == 0 && uint32_t(Result::kBadArgs) == 1);
static_assert(uint32_t(Result::kRejected) == 2 && uint32_t(Result::kQueueFull) == 3);
static_assert(uint32_t(Result::kOffline) == 4);
static_assert(kIOReturnSuccess == 0 && uint32_t(kIOReturnIOError) == 0xe00002ca);
static_assert(uint32_t(kIOReturnBadArgument) == 0xe00002c2 && uint32_t(kIOReturnBusy) == 0xe00002d5);
static_assert(uint32_t(kIOReturnNotReady) == 0xe00002d8 && uint32_t(kIOReturnNoMemory) == 0xe00002bd);
static_assert(uint32_t(kIOReturnNotFound) == 0xe00002f0);

static_assert(uint32_t(kIOReturnError) == 0xe00002bc);
} // namespace layout
} // namespace pectin::v3d_svc
