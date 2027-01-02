#include "submission.hpp"
#include "conversion.hpp"
#include "../../crates/driver-gpu/native/memory.hpp"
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

static void addresses() {
    using namespace pectin::v3d;
    using Arena = PageArena<1u << 20, 512>;
    static BufferIndex index{};
    static_assert(sizeof(index) == 128 * 1024);
    struct Allocation { bool used; uint32_t gpu_va, size_bytes, owner; };
    static Allocation buffers[8192]{};
    PageRange holes[512];
    Arena arena{};
    arena.reset(holes);
    const auto first = arena.take(19), last = arena.take(16);
    const uint32_t a = first.first << 12, b = last.first << 12;
    const auto table = BufferTable::from<8192>(index, buffers);
    // Use a single bin span to observe the actual slot delivered to the
    // production authorization callback as the native index changes.
    auto find = [&](uint32_t va, uint32_t bytes) -> Allocation * {
        static Allocation *selected;
        selected = nullptr;
        const PectinClJob span{va, va + bytes, 0, 0, 0, 0, 0};
        const Endpoints endpoints(span);
        const bool found = pectin_gpu_endpoints(&table, &endpoints, 1,
            [](uintptr_t, uint16_t slot, bool, uint32_t *) noexcept {
                selected = &buffers[slot];
                return true;
            }, nullptr, nullptr);
        return found ? selected : nullptr;
    };
    assert(!find(a, 1));
    buffers[0] = {true, a, 73729, 1};
    buffers[8191] = {true, b, 65536, 2};
    pectin_gpu_index_pages(&index, first, 0);
    pectin_gpu_index_pages(&index, last, 8191);
    assert(find(a, 73729) == buffers && find(a + 65535, 2) == buffers);
    assert(find(a + 73728, 1) == buffers && !find(a + 73728, 2));
    assert(!find(a + 73729, 1) && !find(b - 1, 1));
    assert(find(b, 65536) == buffers + 8191 && !find(b, 65537));
    const auto owns = [&](uint32_t va, uint32_t bytes) {
        auto *entry = find(va, bytes);
        return entry && entry->owner == 1;
    };
    const auto valid = [&](const PectinClJob &job) {
        const Endpoints endpoints(job);
        return pectin_gpu_endpoints(&table, &endpoints, 1,
            [](uintptr_t owner, uint16_t slot, bool, uint32_t *) noexcept {
                return buffers[slot].owner == owner;
            }, nullptr, nullptr);
    };
    assert(valid({a, a + 256, a + 256, a + 272, a + 65536, 8193, 0}));
    assert(!valid({a, a + 1, 0, 0, b, 1, 0}));
    assert(valid({0, 0, a, a + 1, b, 1, 0}));
    assert(!valid({a, a + 1, b, b + 1, 0, 0, 0}));
    assert(!valid({a, a - 1, 0, 0, 0, 0, 0}));
    assert(!valid({a, a, a, a, 0, 0, 0}));

    pectin_gpu_index_pages(&index, first, -1);
    arena.give(first);
    assert(!find(a, 1) && !find(a + 65536, 1) && find(b, 1));
    const auto reused = arena.take(1);
    assert(reused.first == first.first);
    buffers[42] = {true, a, 100, 2};
    pectin_gpu_index_pages(&index, reused, 42);
    assert(!owns(a, 1) && find(a, 100) == buffers + 42 && !find(a, 101));
    assert(!find(a + 65536, 1));
    buffers[42].used = false;
    assert(!find(a, 1));

    pectin_gpu_index_pages(&index, reused, -1);
    pectin_gpu_index_pages(&index, last, -1);
}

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

static void converted_sources() {
    using namespace pectin::v3d;
    static_assert(needs_conversion(kScanoutRgbaHalf));
    static_assert(!needs_conversion(kScanoutBgra));
    static_assert(!needs_conversion(0));
    int a, b;
    struct Buffer {
        bool used;
        int *scanout_source;
        uintptr_t owner;
        uint32_t scanout_pitch;
        uint64_t size_bytes;
    } slots[] = {{false, &a, 7, 64, 256}, {true, &b, 7, 64, 256},
                 {true, &a, 8, 64, 256}, {true, &a, 7, 63, 256},
                 {true, &a, 7, 64, 255}, {true, &a, 7, 64, 256}};
    assert(!find_conversion(slots, 5, &a, 7, 16, 4));
    assert(find_conversion(slots, 6, &a, 7, 16, 4) == &slots[5]);
    assert(find_conversion(slots, 6, &b, 7, 16, 4) == &slots[1]);
    assert(!find_conversion(slots, 6, &a, 7, UINT32_MAX, UINT32_MAX));
    slots[0].used = true;
    assert(find_conversion(slots, 6, &a, 7, 16, 4) == slots);
    slots[0].scanout_source = &b;
    assert(find_conversion(slots, 6, &a, 7, 16, 4) == &slots[5]);
}

int main() {
    converted_sources();
    jobs();
    addresses();
    puts("PASS GPU job replies, display mappings, page reuse and job layouts");
}
