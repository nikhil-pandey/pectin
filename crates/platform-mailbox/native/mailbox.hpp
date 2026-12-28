#pragma once
#include "vc_mailbox.hpp"
#include <stddef.h>

namespace pectin::mbox::property {

// vc_mailbox.cpp retains ownership of the DMA buffer and the interrupt wait.
// These callbacks run synchronously under the same lock as the DMA copies.
struct Callbacks {
    uint64_t (*now)() noexcept;
    uint32_t (*status)() noexcept;
    uint32_t (*read)() noexcept;
    void (*write)(uint32_t) noexcept;
    void (*delay)() noexcept;
    void (*wait)(uint64_t) noexcept;
};

enum class Reply : uint32_t { Received = 0, Full = 1, Timeout = 2 };

struct Sender {
    void *context;
    bool (*send)(void *, uint32_t *, uint32_t) noexcept;
};

static_assert(sizeof(Callbacks) == 48 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, now) == 0 && offsetof(Callbacks, status) == 8);
static_assert(offsetof(Callbacks, read) == 16 && offsetof(Callbacks, write) == 24);
static_assert(offsetof(Callbacks, delay) == 32 && offsetof(Callbacks, wait) == 40);
static_assert(sizeof(Sender) == 16 && alignof(Sender) == 8);
static_assert(offsetof(Sender, context) == 0 && offsetof(Sender, send) == 8);
static_assert(sizeof(FramebufferInfo) == 32 && alignof(FramebufferInfo) == 8);
static_assert(offsetof(FramebufferInfo, phys_addr) == 0 && offsetof(FramebufferInfo, size) == 8);
static_assert(offsetof(FramebufferInfo, width) == 12 && offsetof(FramebufferInfo, height) == 16);
static_assert(offsetof(FramebufferInfo, virtual_height) == 20);
static_assert(offsetof(FramebufferInfo, pitch) == 24 && offsetof(FramebufferInfo, depth) == 28);
static_assert(sizeof(FbAllocDiag) == 48 && alignof(FbAllocDiag) == 4);
static_assert(offsetof(FbAllocDiag, req_w) == 0 && offsetof(FbAllocDiag, req_h) == 4);
static_assert(offsetof(FbAllocDiag, double_buffer) == 8 && offsetof(FbAllocDiag, call_ok) == 12);
static_assert(offsetof(FbAllocDiag, msg_code) == 16 && offsetof(FbAllocDiag, phys_rc) == 20);
static_assert(offsetof(FbAllocDiag, phys_w) == 24 && offsetof(FbAllocDiag, phys_h) == 28);
static_assert(offsetof(FbAllocDiag, alloc_rc) == 32 && offsetof(FbAllocDiag, alloc_base) == 36);
static_assert(offsetof(FbAllocDiag, alloc_size) == 40 && offsetof(FbAllocDiag, pitch) == 44);
static_assert(kClkM2mc == 13 && kClkPixelBvb == 14 && kClkDisp == 16);

extern "C" {
void pectin_mailbox_drain(const Callbacks *, uint32_t owed) noexcept;
Reply pectin_mailbox_send(const Callbacks *, uint32_t address) noexcept;
bool pectin_mailbox_single(Sender, uint32_t *words, uint32_t count, uint32_t tag,
                           uint32_t request_bytes, bool checked) noexcept;
bool pectin_mailbox_framebuffer(Sender, uint32_t width, uint32_t height, uint32_t depth,
                                bool double_buffer, FramebufferInfo *, FbAllocDiag *) noexcept;
bool pectin_mailbox_blank(Sender, uint32_t index, bool blank) noexcept;
bool pectin_mailbox_display_clock(uint32_t id) noexcept;
}

// Send borrows the frame only for this call. The hardware path copies to and
// from a separate DMA arena. Neither Rust nor the firmware retains these words.
template<class Send>
Sender sender(Send &send) noexcept {
    return {&send, [](void *context, uint32_t *words, uint32_t count) noexcept {
        return (*static_cast<Send *>(context))(words, count);
    }};
}

template<unsigned N> struct Tag;

template<class Send, unsigned N>
bool single(Send send, Tag<N> &tag, bool checked = false) noexcept {
    static_assert(N + 6 <= 1024, "mailbox arena exceeded");
    uint32_t words[N + 6]{};
    for (unsigned i = 0; i < N; ++i) words[5 + i] = tag.data[i];
    const bool ok = pectin_mailbox_single(sender(send), words, N + 6, tag.id, tag.status, checked);
    // Firmware can return partial data on failure. Keep it for diagnostics.
    tag.status = words[4];
    for (unsigned i = 0; i < N; ++i) tag.data[i] = words[5 + i];
    return ok;
}

template<class Send>
bool framebuffer(Send send, uint32_t width, uint32_t height, uint32_t depth,
                 bool double_buffer, FramebufferInfo &out, FbAllocDiag &diag) noexcept {
    return pectin_mailbox_framebuffer(sender(send), width, height, depth, double_buffer, &out, &diag);
}

template<class Send>
bool blank_selected(Send send_locked, uint32_t index, bool blank) noexcept {
    return pectin_mailbox_blank(sender(send_locked), index, blank);
}

} // namespace pectin::mbox::property

namespace pectin::display_guard {

extern "C" bool pectin_mailbox_frame(const uint32_t *words, uint32_t count, uint32_t tag,
                                     uint32_t capacity, uint32_t required) noexcept;

inline bool frame(const uint32_t *words, uint32_t count, uint32_t tag,
                  uint32_t capacity, uint32_t required) noexcept {
    return pectin_mailbox_frame(words, count, tag, capacity, required);
}

} // namespace pectin::display_guard
