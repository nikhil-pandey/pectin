#include "service_class.hpp"
#include "v3d71_hw.hpp"
#include <initializer_list>
#include <cassert>
#include <cstdio>
#include <cstring>

using namespace pectin;
using namespace pectin::v3d_svc;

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

namespace {
enum class Fail { Table, Object, Initialize, Attach, Start, None };
Fail fail;
alignas(16) uint8_t object[512];
uint64_t methods[10], parent;
auto *provider = reinterpret_cast<IOService *>(&parent);
auto *client = reinterpret_cast<IOService *>(object);
unsigned constructed, initialized, attached, started, released;
ServiceClass<sizeof object> service{};
}

extern "C" void *kpi_IOMallocData(size_t n) {
    if (n == sizeof methods) return fail == Fail::Table ? nullptr : methods;
    assert(n == sizeof object);
    memset(object, 0x66, n);
    return fail == Fail::Object ? nullptr : object;
}
extern "C" void kpi_IOUserClient_ctor(void *memory, const OSMetaClass *meta) {
    assert(memory == object && meta == service.type.as_meta());
    for (auto byte : object) assert(!byte);
    ++constructed;
}
extern "C" void kpi_OSMetaClass_instanceConstructed(const OSMetaClass *meta) {
    assert(meta == service.type.as_meta());
    uint64_t *table;
    memcpy(&table, object, sizeof table);
    assert(table == methods + 2 && table[3] == 71 && table[4] == 92);
}
extern "C" bool kpi_IOService_attach(IOService *node, IOService *parentNode) {
    assert(node == client && parentNode == provider && initialized == 1);
    ++attached;
    return fail != Fail::Attach;
}
extern "C" bool kpi_IOService_start(IOService *node, IOService *parentNode) {
    assert(node == client && parentNode == provider && attached == 1);
    ++started;
    return fail != Fail::Start;
}
extern "C" void kpi_OSObject_release(const OSObject *node) {
    assert(node == reinterpret_cast<const OSObject *>(object));
    ++released;
}

int main() {
    const uint64_t base[10] = {0, 0, 0, 0, 0, 0, 92};
    auto configure = [](uint64_t *table) { table[3] = 71; };
    fail = Fail::Table;
    assert(!service.prepare(base, 8, configure) && !service.methods);
    fail = Fail::None;
    assert(service.prepare(base, 8, configure) && base[5] == 0);
    auto init = [](IOService *node) {
        assert(client == node && constructed == 1);
        ++initialized;
        return fail != Fail::Initialize;
    };
    assert(service.open(provider, nullptr, init) == kIOReturnBadArgument && !constructed);
    const Fail cases[] = {Fail::Object, Fail::Initialize, Fail::Attach, Fail::Start, Fail::None};
    for (auto failure : cases) {
        fail = failure;
        constructed = initialized = attached = started = released = 0;
        auto *sentinel = reinterpret_cast<IOUserClient *>(provider);
        auto *reply = sentinel;
        const auto result = service.open(provider, &reply, init);
        assert(constructed == unsigned(fail != Fail::Object) && initialized == constructed);
        assert(attached == unsigned(fail >= Fail::Attach) && started == unsigned(fail >= Fail::Start));
        if (fail == Fail::None) {
            assert(!released && result == kIOReturnSuccess && reply == reinterpret_cast<IOUserClient *>(client));
        } else {
            assert(released == constructed && reply == sentinel);
            assert(result == (fail == Fail::Object ? kIOReturnNoMemory : kIOReturnError));
        }
    }

    for (bool ok : {false, true}) {
        Publication entry{};
        unsigned calls = 0;
        auto build = [&] {
            assert(!entry.current());
            assert(!entry.install([&] { assert(false); return provider; }));
            ++calls;
            return ok ? provider : nullptr;
        };
        assert(entry.install(build) == ok && entry.install(build) == ok);
        assert(calls == 1 && entry.current() == (ok ? provider : nullptr));
    }
    puts("PASS GPU class construction, client release and one-time publication");
}
