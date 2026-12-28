#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci::command {

enum Register : uint32_t {
    block = 0x04, argument = 0x08, issue = 0x0c, response = 0x10,
    data = 0x20, present = 0x24, interrupt = 0x30
};
enum Event : uint32_t { complete = 1, finished = 2, readable = 32, error = 0x8000 };
constexpr uint64_t timeout = 100000, busy_timeout = 500000, block_timeout = 1000000;

struct Request {
    unsigned index;
    uint32_t parameter, flags;
    unsigned bytes = 0;

    template<class IO>
    void start(IO &io) const;
};

using Write = void (*)(void *, uint32_t, uint32_t) noexcept;

struct Callbacks {
    void *context;
    Write write;
    bool (*available)(void *, unsigned) noexcept;
    uint32_t (*poll)(void *, Event, uint64_t, unsigned) noexcept;
    void (*recover)(void *) noexcept;
    void (*inhibited)(void *, unsigned) noexcept;
    void (*busy_expired)(void *, unsigned) noexcept;
    void (*receive)(void *) noexcept;
    void (*reply)(void *) noexcept;
};

static_assert(sizeof(Request) == 16 && alignof(Request) == 4);
static_assert(offsetof(Request, index) == 0 && offsetof(Request, parameter) == 4);
static_assert(offsetof(Request, flags) == 8 && offsetof(Request, bytes) == 12);
static_assert(sizeof(Callbacks) == 72 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, write) == 8);
static_assert(offsetof(Callbacks, available) == 16 && offsetof(Callbacks, poll) == 24);
static_assert(offsetof(Callbacks, recover) == 32 && offsetof(Callbacks, inhibited) == 40);
static_assert(offsetof(Callbacks, busy_expired) == 48 && offsetof(Callbacks, receive) == 56);
static_assert(offsetof(Callbacks, reply) == 64);

extern "C" void pectin_sdhci_start(Request, void *, Write) noexcept;
extern "C" bool pectin_sdhci_execute(Request, const Callbacks *) noexcept;

// CMD19 tuning issues the request and then polls BRR itself.
template<class IO>
void Request::start(IO &io) const {
    pectin_sdhci_start(*this, &io, [](void *ctx, uint32_t offset, uint32_t value) noexcept {
        static_cast<IO *>(ctx)->wr32(offset, value);
    });
}

constexpr Request read(unsigned index, uint32_t parameter, unsigned bytes) {
    return {index, parameter, 0x3a, bytes};
}

template<class IO, class Host>
bool execute(IO &io, Host &host, Request request, uint32_t *reply, uint8_t *payload) {
    // Both references may denote the same object. Keep all buffer access
    // native and lend the context only for this synchronous call.
    struct Context {
        IO &io;
        Host &host;
        uint32_t *reply;
        uint8_t *payload;
        unsigned bytes;
    } context{io, host, reply, payload, request.bytes};
    const Callbacks callbacks{
        &context,
        [](void *p, uint32_t offset, uint32_t value) noexcept {
            static_cast<Context *>(p)->io.wr32(offset, value);
        },
        [](void *p, unsigned mask) noexcept { return static_cast<Context *>(p)->host.available(mask); },
        [](void *p, Event event, uint64_t budget, unsigned spins) noexcept {
            return static_cast<Context *>(p)->host.poll(event, budget, spins);
        },
        [](void *p) noexcept { static_cast<Context *>(p)->host.recover(); },
        [](void *p, unsigned index) noexcept { static_cast<Context *>(p)->host.inhibited(index); },
        [](void *p, unsigned index) noexcept { static_cast<Context *>(p)->host.busy_expired(index); },
        [](void *p) noexcept {
            auto &ctx = *static_cast<Context *>(p);
            ctx.host.receive(ctx.payload, ctx.bytes);
        },
        [](void *p) noexcept {
            auto &ctx = *static_cast<Context *>(p);
            if (ctx.reply)
                for (unsigned i = 0; i < 4; ++i) ctx.reply[i] = ctx.io.rd32(response + i * 4);
        },
    };
    return pectin_sdhci_execute(request, &callbacks);
}

} // namespace pectin::sdhci::command
