#include "submission.hpp"
#include <cassert>
#include <cstdio>
#include <cstring>

// The Rust diagnostic cases emit the complete word arrays. Keep verifying
// the native TFU and CSD wire layouts against those offsets.
static_assert(offsetof(PectinTfuJob, icfg) == 0 && offsetof(PectinTfuJob, iia) == 4);
static_assert(offsetof(PectinTfuJob, iis) == 8 && offsetof(PectinTfuJob, ica) == 12);
static_assert(offsetof(PectinTfuJob, iua) == 16 && offsetof(PectinTfuJob, ioa) == 20);
static_assert(offsetof(PectinTfuJob, ios) == 24 && offsetof(PectinTfuJob, ioc) == 28);
static_assert(offsetof(PectinTfuJob, coef) == 32 && sizeof(PectinTfuJob) == 48);
static_assert(offsetof(PectinCsdJob, cfg) == 0 && offsetof(PectinCsdJob, cfg7) == 28 && sizeof(PectinCsdJob) == 32);

static void jobs() {
    using namespace pectin;
    using namespace v3d_svc;
    using Status = v3d::V2Result;
    static unsigned calls;
    static bool finished;
    static Status queued;
    auto sync = +[](const PectinClBatch &job, uintptr_t owner, uint64_t *dt) noexcept {
        assert(owner == 71 && job.post_sync_handles[3] == 54);
        ++calls;
        *dt = 41;
        return finished;
    };
    auto enqueue = +[](const PectinQueuedTfu &job, uintptr_t owner, uint64_t *seq) noexcept {
        assert(owner == 93 && job.bo_handles[63] == 25);
        ++calls;
        *seq = 0x100000005ull;
        return queued;
    };
    IOExternalMethodArguments request{};
    alignas(8) unsigned char storage[sizeof(PectinQueuedTfu) + 2]{};
    PectinClBatch batch{};
    batch.post_sync_handles[3] = 54;
    memcpy(storage + 1, &batch, sizeof batch);
    request.structureInputSize = sizeof batch;
    assert(submit(request, 71, sync) == kIOReturnBadArgument);
    request.structureInput = storage + 1;
    --request.structureInputSize;
    assert(submit(request, 71, sync) == kIOReturnBadArgument && !calls);
    ++request.structureInputSize;
    finished = true;
    assert(submit(request, 71, sync) == kIOReturnSuccess && calls == 1);
    uint64_t output[] = {99, 98, 97, 96};
    request.scalarOutput = output;
    request.scalarOutputCount = 4;
    finished = false;
    assert(submit(request, 71, sync) == kIOReturnIOError && calls == 2);
    assert(output[0] == 99 && request.scalarOutputCount == 4);
    finished = true;
    assert(submit(request, 71, sync) == kIOReturnSuccess && calls == 3);
    assert(output[0] == 41 && request.scalarOutputCount == 1);
    PectinQueuedTfu job{};
    job.bo_handles[63] = 25;
    memcpy(storage + 1, &job, sizeof job);
    request.structureInputSize = sizeof job - 1;
    assert(submit(request, 93, enqueue) == kIOReturnBadArgument);
    request.structureInputSize = sizeof job + 1;
    request.scalarOutputCount = 0;
    assert(submit(request, 93, enqueue) == kIOReturnBadArgument);
    request.scalarOutputCount = 4;
    request.scalarOutput = nullptr;
    assert(submit(request, 93, enqueue) == kIOReturnBadArgument && calls == 3);
    request.scalarOutput = output;
    const struct { Status result; IOReturn code; } failures[] = {
        {Status::kRejected, static_cast<IOReturn>(0xe00002e2u)},
        {Status::kQueueFull, kIOReturnBusy}, {Status::kOffline, kIOReturnNotReady},
        {Status::kBadArgs, kIOReturnBadArgument}
    };
    for (auto failure : failures) {
        queued = failure.result;
        assert(submit(request, 93, enqueue) == failure.code);
        assert(output[0] == 41 && request.scalarOutputCount == 4);
    }
    queued = Status::kOk;
    assert(submit(request, 93, enqueue) == kIOReturnSuccess && calls == 8);
    assert(output[0] == 0x100000005ull && output[1] == 98 && request.scalarOutputCount == 1);

    unsigned allocations = 0;
    auto acquire = [&](v3d::BoCreateResult &bo) {
        bo = {1, 2, 0x100000000ull};
        return ++allocations > 1;
    };
    assert(publish_buffer(request, kIOReturnNoMemory, acquire) == kIOReturnBadArgument && !allocations);
    request.scalarOutputCount = 4;
    assert(publish_buffer(request, kIOReturnNoMemory, acquire) == kIOReturnNoMemory);
    assert(request.scalarOutputCount == 4 && output[0] == 0x100000005ull);
    assert(publish_buffer(request, kIOReturnNotFound, acquire) == kIOReturnSuccess);
    assert(request.scalarOutputCount == 3 && output[0] == 1 && output[1] == 2 &&
           output[2] == 0x100000000ull && output[3] == 96);
}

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

int main() {
    jobs();
    puts("PASS GPU job replies, display mappings and job layouts");
}
