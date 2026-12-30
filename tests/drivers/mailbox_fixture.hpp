#pragma once
#include "../../crates/platform-mailbox-channel/native/channel.hpp"

// Supply the existing single-threaded firmware workloads through the same
// synchronous FIFO and separate DMA buffer as the driver. A write immediately
// queues the matching reply. The workload controls all returned frame words.
namespace pectin::mbox::property {

template<auto Respond>
struct SimulatedChannel {
    static inline uint32_t words[1024], count, message, owed;

    static inline constexpr Channel channel{
        []() noexcept { return true; },
        []() noexcept { return false; },
        []() noexcept {},
        []() noexcept -> uint64_t { return 0; },
        []() noexcept { return message ? 0u : 0x40000000u; },
        []() noexcept {
            const auto reply = message;
            message = 0;
            return reply;
        },
        [](uint32_t request) noexcept {
            Respond(words, count);
            message = request;
        },
        []() noexcept {},
        [](uint64_t) noexcept {},
        &owed,
        [](const uint32_t *frame, uint32_t length) noexcept {
            count = length;
            for (uint32_t i = 0; i < length; ++i) words[i] = frame[i];
            return 0x06000000u;
        },
        []() noexcept {},
        [](uint32_t *frame, uint32_t length) noexcept {
            for (uint32_t i = 0; i < length; ++i) frame[i] = words[i];
        },
        [](const char *, uint32_t, uint32_t) noexcept {},
    };
};

} // namespace pectin::mbox::property

#ifdef PECTIN_RUST_BOARD
#include "properties.hpp"

namespace pectin::mbox::property {

template<class Send>
struct Firmware {
    static inline Send *current;

    static void respond(uint32_t *words, uint32_t count) noexcept {
        // The generic senders return the transport outcome separately.
        // Fill omitted status words and preserve explicit failed replies.
        const bool ok = (*current)(words, count);
        if (ok && !words[1]) words[1] = 0x80000000u;
        if (!ok && words[1] == 0x80000000u) words[1] = 0x80000001u;
    }

    explicit Firmware(Send &send) noexcept { current = &send; }
    ~Firmware() { current = nullptr; }

    Sender sender(bool locked = false) const noexcept {
        return {&SimulatedChannel<respond>::channel, locked};
    }
};

template<class Send, unsigned N>
bool single(Send send, Tag<N> &tag, bool checked = false) noexcept {
    return single(Firmware(send).sender(), tag, checked);
}

template<class Send>
bool framebuffer(Send send, uint32_t width, uint32_t height, uint32_t depth,
                 bool double_buffer, FramebufferInfo &out, FbAllocDiag &diag) noexcept {
    return framebuffer(Firmware(send).sender(), width, height, depth, double_buffer, out, diag);
}

template<class Send>
bool blank_selected(Send send, uint32_t index, bool blank) noexcept {
    return blank_selected(Firmware(send).sender(true), index, blank);
}

} // namespace pectin::mbox::property
#endif
