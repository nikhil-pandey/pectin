// Check native IOKit arguments and queue callbacks against Rust.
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
    startup();
    commands();
    polled(16);
    polled(2);
}
