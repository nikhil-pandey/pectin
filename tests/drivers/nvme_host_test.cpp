// Check the native argument layouts, DMA snapshots and queue callbacks against Rust.
#include "../../crates/driver-nvme/native/nvme.hpp"
#include <cassert>
#include <cstring>

using namespace pectin::nvme::protocol;

// Both fixture queues complete synchronously with the original zero deadline.
constexpr Clock fixture_clock{
    []() noexcept -> uint64_t { return 0; },
    [](uint64_t) noexcept -> uint64_t { return 0; },
};

// Exercise the production DSM builder through a one-range Unmap. Capture the
// private command as the queue stores it and remove only the assigned tag.
static Command deallocate(uint64_t page) {
    struct Capture {
        uint64_t physical;
        Command command;
    };
    static Capture capture;
    capture = {page, {}};
    const Operations operations{
        [](void *, bool) noexcept { return Claim{0, nullptr}; },
        [](void *) noexcept -> Submission { return {io_depth, 4, 1, 0, 0, true, true}; },
        [](void *ctx, uint32_t, uint16_t, uint16_t, const Command *cmd) noexcept {
            auto &command = static_cast<Capture *>(ctx)->command;
            command = *cmd;
            command.word[0] &= 0xffff;
        },
        [](void *, uint32_t, bool) noexcept {},
        fixture_clock,
        [](void *, uint32_t, uint64_t, WaitPhase, bool) noexcept { return Wait{}; },
        [](void *, bool) noexcept { return 0u; },
        [](void *, uint32_t, bool, bool) noexcept {},
        [](void *, bool) noexcept {},
    };
    const Trim io{&operations,
        [](const Range *, uint32_t, uint64_t *physical, void **owner) noexcept {
            *physical = capture.physical;
            *owner = &capture;
            return true;
        },
        [](void *, bool) noexcept {}};
    const Extent extent{0, 1};
    const bool ok = pectin_nvme_unmap(&extent, 1, 1, &io);
    assert(ok);
    return capture.command;
}

static void smart_requests() {
    using namespace pectin;
    using namespace pectin::nvme::smart;
    Request r{};
    IOExternalMethodArguments a{};
    constexpr uint64_t address = 0x1234567834567890;
    assert(decode(0, a, r) == kIOReturnBadArgument);
    a.scalarInput = &address;
    a.scalarInputCount = 1;
    assert(!decode(0, a, r) && r.read == Read::health && r.size == 512 && r.destination == address);
    assert(decode(4, a, r) == kIOReturnUnsupported);
    a.asyncWakePort = 1;
    assert(decode(0, a, r) == kIOReturnBadArgument);
    a = {};
    uint64_t output;
    a.scalarOutput = &output;
    a.scalarOutputCount = 1;
    assert(!decode(18, a, r) && r.read == Read::warning);
    a = {};
    uint8_t input[17]{};
    memcpy(input+1, &address, 8);
    a.structureInput = input+1;
    a.structureInputSize = 12;
    assert(!decode(1, a, r) && r.read == Read::controller && r.destination == address && r.size == 4096);
    input[9] = 1;
    assert(!decode(1, a, r) && r.read == Read::first_namespace);
    input[9] = 2;
    assert(decode(1, a, r) == kIOReturnUnsupported);
    assert(decode(5, a, r) == kIOReturnBadArgument);
    a.structureInputSize = 16;
    assert(!decode(5, a, r) && r.size == 4);
    input[13] = 127;
    assert(!decode(5, a, r) && r.size == 512 && r.read == Read::health && r.destination == address);
    input[13] = 128;
    assert(decode(5, a, r) == kIOReturnBadArgument);
    memset(input+13, 255, 4);
    assert(decode(5, a, r) == kIOReturnBadArgument);
    input[9] = 3;
    assert(decode(5, a, r) == kIOReturnUnsupported);
    memset(input+1, 0, 16);
    assert(decode(1, a, r) == kIOReturnBadArgument);
    a.structureInputSize = 12;
    assert(decode(1, a, r) == kIOReturnBadArgument);
}

static void smart_sampling() {
    using namespace pectin::nvme;
    SmartHealth summary{};
    smart::HealthLog log{};
    uint8_t dma[512]{};
    unsigned reads = 0;
    auto fetch = [&]() -> const uint8_t * { return ++reads == 2 ? nullptr : dma; };
    dma[0] = 2;
    dma[1] = 42;
    dma[2] = 1;
    dma[47] = 0x80;
    dma[511] = 0xa5;
    assert(log.sample(0, summary, fetch) && summary.critical_warning == 2 && summary.temperature_k == 298);
    assert(!memcmp(log.bytes, dma, sizeof dma));
    memset(dma, 0, sizeof dma);
    assert(log.sample(29999999, summary, fetch) && reads == 1 && log.bytes[47] == 0x80 && log.bytes[511] == 0xa5);
    assert(!log.sample(30000000, summary, fetch));
    assert(!log.sample(59999999, summary, fetch) && reads == 2);
    dma[5] = 13;
    assert(log.sample(60000000, summary, fetch) && reads == 3 && summary.pct_used == 13);
    assert(!summary.critical_warning && !memcmp(log.bytes, dma, sizeof dma));
}

static void commands() {
    constexpr uint64_t page = 0x1122334455667000ULL;
    const auto trim = deallocate(page);
    assert(trim.word[0] == 9 && trim.word[10] == 0 && trim.word[11] == 4);
}

struct Device {
    unsigned depth, submitted = 0, acknowledged = 0, step = 0;
    bool late = false, failed = false;
    Completion entry{};

    void store(unsigned slot, const Command &c) {
        assert(step++ == 0 && slot == submitted % depth);
        assert(c.word[0] == (((submitted % 65535) + 1) << 16 | 1));
        entry.id = uint16_t(c.word[0] >> 16);
        entry.result = 0x12345678;
        entry.status = uint16_t(((acknowledged / depth) % 2 == 0) | (failed ? 2 : 0));
    }
    void ring_at(uint32_t offset, uint16_t index) {
        assert(offset == 0x1000 || offset == 0x1004);
        if (offset == 0x1000) {
            assert(step++ == 1 && index == ++submitted % depth);
        } else {
            assert(step == 3 && index == ++acknowledged % depth);
            entry = {};  // the controller can immediately reclaim this slot
            step = 0;
        }
    }
    // The polled path looks without waiting; a late completion is simply not there yet.
    const Completion *peek(unsigned slot, bool phase) {
        if (late) return nullptr;
        assert(step++ == 2 && slot == acknowledged % depth);
        assert(phase == bool(entry.status & 1));
        return &entry;
    }
};

// IOPolledInterface's startIO posts a command, checkForWork reaps it, across the ring's wrap.
static void polled(unsigned depth) {
    Cursor cursor;
    cursor.reset();
    Device device{depth};
    // The production poller issues one sector at LBA 5 and acknowledges
    // each completion before returning. Save the observed ID before reuse.
    uint64_t list[list_capacity]{};
    const Buffer buffer{
        nullptr, nullptr, list, 0, 6, 512, 512,
        [](void *, uint64_t, uint64_t *length) noexcept -> uint64_t {
            *length = 512;
            return 0x1000;
        },
        [](const void *, uint64_t, uint64_t) noexcept {},
        []() noexcept {}, nullptr, nullptr,
    };
    PollState state{};
    const auto issue = [&] {
        const auto admission = pectin_nvme_polled_request(&state, 1, 0, 5 * 512, 512, 512, buffer.total, buffer.sector);
        assert(admission == Admission::accepted);
        const auto posted = poll(device, cursor, depth, 0, 4, buffer, state, true);
        assert(!posted.complete);
        return state.id;
    };
    const auto reap = [&](uint16_t &seen, Outcome &result) {
        const auto id = device.entry.id;
        const auto checked = poll(device, cursor, depth, 0, 4, buffer, state, false);
        if (!checked.complete) return false;
        seen = id;
        result = checked.outcome;
        return true;
    };
    for (unsigned i = 0; i < 4 * depth + 3; ++i) {
        device.late = true;
        const auto id = issue();
        uint16_t seen = 0;
        Outcome result{};
        assert(!reap(seen, result));   // still running
        device.late = false;
        assert(reap(seen, result) && seen == id && result == Outcome::success);
    }
    device.failed = true;
    const auto id = issue();
    uint16_t seen = 0;
    Outcome result{};
    assert(reap(seen, result) && seen == id && result == Outcome::device_error);
}

static void reports() {
    uint8_t bytes[4096]{};
    pectin::nvme::ControllerInfo info{};
    const pectin::nvme::Report page{bytes};
    memcpy(bytes + 4, " S1   ", 6);
    memset(bytes + 24, 'X', 40);
    bytes[25] = 0xff;
    bytes[64] = 'R';
    bytes[77] = 1;
    bytes[273] = 2;
    bytes[276] = 3;
    bytes[520] = 4;
    bytes[525] = 1;
    bytes[333] = 1;
    bytes[336] = 8;
    page.controller(info);
    assert(!strcmp(info.serial, " S1") && !strcmp(info.firmware, "R"));
    assert(strlen(info.model) == 40 && info.model[1] == ' ');
    assert(info.supports_vwc && info.supports_trim);
    assert(info.hmpre_pages == 512 && info.hmmin_pages == 3);
    assert(info.hmminds_pages == 256 && info.hmmaxd == 8);
    assert(info.max_transfer_bytes == 8192);
    for (unsigned mdts = 0; mdts <= 255; ++mdts) {
        bytes[77] = mdts;
        page.controller(info);
        const auto bound = mdts && mdts < 9 ? 4096u << mdts : 2097152u;
        assert(info.max_transfer_bytes == bound);
    }
    for (unsigned min = 0; min < 16; ++min)
        assert(Timing::decode(0, 0xfff0ffffu | (min << 16)).supports_pages == (min == 0));
    memset(bytes, 0, sizeof bytes);
    bytes[26] = 0x1f;
    bytes[190] = 12;
    assert(!page.first_namespace(info));
    bytes[4] = 7;
    for (unsigned n = 0; n < 256; n++) {
        bytes[190] = n;
        assert(page.first_namespace(info) == (n >= 9 && n <= 16));
        if (n >= 9 && n <= 16) assert(info.sector_bytes == 1u << n);
    }
    assert(info.total_blocks == 7ULL << 32);
    bytes[1] = 44;
    bytes[2] = 1;
    bytes[39] = 0x80;
    bytes[40] = 99;
    bytes[48] = 7;
    bytes[112] = 4;
    bytes[128] = 3;
    bytes[160] = 2;
    const auto smart = page.health();
    assert(smart.valid && smart.temperature_k == 300 && smart.avail_spare_thresh == 7);
    assert(smart.data_units_read == 1ULL << 63 && smart.data_units_written == 7);
    assert(smart.power_cycles == 4 && smart.power_on_hours == 3 && smart.media_errors == 2);
}

static void startup() {
    for (unsigned value = 0; value < 4096; ++value) {
        const auto cap = Timing::decode((value << 24) | 0xffffff, value >> 8);
        assert(cap.stride == (4u << (value >> 8)));
        assert(cap.timeout_ms == ((value & 255) ? (value & 255) * 500 : 5000));
    }

    struct Registers {
        unsigned count{};
        void wr32(unsigned offset, unsigned word) {
            const unsigned offsets[] = {20, 36, 40, 44, 48, 52, 20};   // no INTMS (12) with MSI-X
            const unsigned values[] = {0, 0x1f001f, 0x1000, 16, 0x2000, 17, 0x460001};
            assert(count < 7 && offset == offsets[count] && word == values[count]);
            ++count;
        }
    };
    for (unsigned fail = 0; fail <= 5; ++fail) {
        Registers regs;
        unsigned steps = 0, allocations = 0;
        bool published = false;
        auto wait = [&](bool enabled) {
            assert(enabled == (steps == 1) && enabled == published);
            assert(regs.count == (enabled ? 7u : 1u));   // INTMS stays untouched with MSI-X
            return ++steps != fail;
        };
        auto prepare = [&](unsigned id) -> QueueAddresses {
            assert(allocations++ == id && steps == (id ? 3u : 1u));
            if (id) return {0x1200003000, 0x1300004000};
            return {0x1000001000, 0x1100002000};
        };
        auto barrier = [&] {
            assert(regs.count == 6 && steps == 1 && allocations == 1);
            published = true;
        };
        auto submit = [&](const Command &cmd) {
            assert(published && regs.count == 7);
            if (steps == 2) {
                assert(cmd.word[0] == 9 && cmd.word[10] == 7 && !cmd.word[11]);
            } else {
                const bool sq = steps == 4;
                assert(cmd.word[0] == (sq ? 1u : 5u) && cmd.word[10] == 0x3f0001);
                assert(cmd.word[6] == (sq ? 0x3000u : 0x4000u));
                assert(cmd.word[7] == (sq ? 18u : 19u));
            }
            return ++steps != fail;
        };
        struct Context {
            Registers &registers;
            decltype(wait) &check;
            decltype(prepare) &allocate;
            decltype(barrier) &publish;
            Cursor admin{};
        } context{regs, wait, prepare, barrier};
        struct AdminPort {
            decltype(submit) &check;
            Completion entry{};
            uint64_t timeout{};
            void store(uint16_t, const Command &tagged) {
                // The same command checks now run after the queue assigned its tag.
                entry.id = uint16_t(tagged.word[0] >> 16);
                Command original = tagged;
                original.word[0] &= 0xffff;
                entry.status = check(original) ? 1 : 3;
            }
            void ring_at(uint32_t offset, uint16_t) {
                if (offset == 0x1004) entry = {};
            }
            const Completion *wait(uint16_t, bool, uint64_t) { return &entry; }
            void record_error(bool) {}
        } port{submit};
        const Startup callbacks{
            &context,
            [](void *p, uint32_t offset, uint32_t word) noexcept {
                static_cast<Context *>(p)->registers.wr32(offset, word);
            },
            // A zero budget allows one status observation for each wait.
            [](void *) noexcept { return 0u; },
            [](void *) noexcept { return uint64_t{0}; },
            [](void *p) noexcept -> uint32_t {
                auto &ctx = *static_cast<Context *>(p);
                const bool enabled = ctx.registers.count == 7;
                return ctx.check(enabled) ? enabled : !enabled;
            },
            [](void *, uint32_t) noexcept { assert(false); },
            [](void *p, uint32_t id, Cursor initial) noexcept {
                auto &ctx = *static_cast<Context *>(p);
                assert(!initial.tail && !initial.head && initial.next == 1 && initial.phase);
                if (id == 0) ctx.admin = initial;
                return ctx.allocate(id);
            },
            [](void *p) noexcept { static_cast<Context *>(p)->publish(); },
            admin_port(port, context.admin, admin_depth, 0, 4, fixture_clock),
        };
        assert(pectin_nvme_start(&callbacks) == !fail);
        assert(steps == (fail ? fail : 5));
        assert(allocations == (fail == 1 ? 0u : fail == 2 || fail == 3 ? 1u : 2u));
    }
}

int main() {
    smart_requests();
    smart_sampling();
    startup();
    reports();
    commands();
    polled(16);
    polled(2);
}
