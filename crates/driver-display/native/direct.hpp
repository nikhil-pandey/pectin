// SPDX-License-Identifier: MIT
#pragma once

#include "display_bcm2712.hpp"
#include "v3d71_hw.hpp"

namespace pectin::display {

struct ScanoutRequest {
    uint64_t argument;
    uint32_t words;
    bool valid;
};
static_assert(PECTIN_FRAMEBUFFER_INFO == 9 && PECTIN_FRAMEBUFFER_VA == 10);
static_assert(PECTIN_ACQUIRE_SCANOUT == 16 && PECTIN_FLIP_SCANOUT == 17);
static_assert(sizeof(ScanoutRequest) == 16 && alignof(ScanoutRequest) == 8);
static_assert(offsetof(ScanoutRequest, argument) == 0 && offsetof(ScanoutRequest, words) == 8);
static_assert(offsetof(ScanoutRequest, valid) == 12);
static_assert(sizeof(FramebufferDesc) == 32 && alignof(FramebufferDesc) == 8);
static_assert(offsetof(FramebufferDesc, phys_addr) == 0 && offsetof(FramebufferDesc, width) == 8);
static_assert(offsetof(FramebufferDesc, height) == 12 && offsetof(FramebufferDesc, stride) == 16);
static_assert(offsetof(FramebufferDesc, size) == 20 && offsetof(FramebufferDesc, hdr_white) == 24);

extern "C" ScanoutRequest pectin_scanout_request(uint32_t, const uint64_t *, uint32_t) noexcept;
extern "C" void pectin_scanout_framebuffer_reply(const FramebufferDesc *, uint32_t, uint64_t *, uint32_t) noexcept;
extern "C" void pectin_scanout_acquired(const ScanoutBuffer *, uint32_t, uint32_t, uint64_t *, uint32_t) noexcept;

inline ScanoutRequest scanout_request(uint32_t selector, const IOExternalMethodArguments &args) noexcept {
    return pectin_scanout_request(selector, args.scalarInputCount ? args.scalarInput : nullptr,
                                  args.scalarOutput ? args.scalarOutputCount : 0u);
}

enum class DirectAction : uint32_t {
    Acquire, Drawn, Failed, Untouched, Forget, Open, Close, Swapped, Display, WaitTint, Again, Tint, Redisplay
};
struct DirectCommand {
    DirectAction action;
    uint32_t surface, value, argument, detail, display;
};
static_assert(sizeof(DirectCommand) == 24 && alignof(DirectCommand) == 4);
static_assert(offsetof(DirectCommand, action) == 0 && offsetof(DirectCommand, surface) == 4);
static_assert(offsetof(DirectCommand, value) == 8 && offsetof(DirectCommand, argument) == 12);
static_assert(offsetof(DirectCommand, detail) == 16 && offsetof(DirectCommand, display) == 20);
static_assert(sizeof(ScanoutBuffer) == 112 && alignof(ScanoutBuffer) == 8);
static_assert(offsetof(ScanoutBuffer, index) == 0 && offsetof(ScanoutBuffer, front) == 4);
static_assert(offsetof(ScanoutBuffer, phys) == 8 && offsetof(ScanoutBuffer, size) == 16);
static_assert(offsetof(ScanoutBuffer, hdr_white) == 20 && offsetof(ScanoutBuffer, tint) == 24);
static_assert(offsetof(ScanoutBuffer, colors) == 32);

extern "C" bool pectin_scanout_direct(const uint64_t *, uint32_t, uint32_t, DirectCommand *) noexcept;
extern "C" void pectin_scanout_tint_reply(const tint::Colors *, uint32_t, uint32_t, uint64_t *) noexcept;
extern "C" void pectin_scanout_direct_reply(const ScanoutBuffer *, bool, uint32_t, uint32_t, uint64_t *) noexcept;

// The validated request is a copy. Rust releases all borrows of shared display
// and swap records before sleeping. The native service owns task references.
inline IOReturn dispatch_direct(const DirectCommand &cmd, task_t task, uintptr_t owner,
                               IOExternalMethodArguments &args) noexcept {
    using Action = DirectAction;
    const auto sid = cmd.surface;
    auto *out = args.scalarOutput;
    switch (cmd.action) {
        case Action::Drawn:
        case Action::Failed:
        case Action::Untouched: {
            const auto draw = cmd.action == Action::Drawn ? DirectDraw::drawn
                            : cmd.action == Action::Untouched ? DirectDraw::untouched : DirectDraw::failed;
            return direct_finish(task, owner, cmd.display, sid, cmd.value, draw, cmd.argument)
                ? kIOReturnSuccess : kIOReturnUnsupported;
        }
        case Action::Forget:
            if (!owns_dual_presentation(task, owner)) return kIOReturnUnsupported;
            direct_forget(sid);
            v3d::drop_tinted_conversion(sid, task, owner);
            return kIOReturnSuccess;
        case Action::WaitTint: {
            const uint32_t given_up[2] = {cmd.value, cmd.argument};
            uint32_t which = 0, surface = 0, change = 0;
            const auto result = tint_wait(task, owner, given_up, which, surface, change);
            out[0] = which;
            out[1] = surface;
            out[2] = change;
            args.scalarOutputCount = 3;
            return result;
        }
        case Action::Tint: {
            tint::Colors colors;
            uint32_t white = 0;
            const auto tint = tint_of(cmd.display, colors, white);
            pectin_scanout_tint_reply(&colors, tint, white, out);
            args.scalarOutputCount = 12;
            return kIOReturnSuccess;
        }
        case Action::Redisplay:
            if (!owns_dual_presentation(task, owner)) return kIOReturnUnsupported;
            if (!cmd.value) v3d::drop_tinted_conversion(sid, task, owner);
            else if (!v3d::register_scanout_conversion(sid, task, owner, cmd.value, cmd.argument, cmd.detail))
                return kIOReturnBadArgument;
            return show_again(task, owner, cmd.display, sid);
        case Action::Open: {
            const auto ticket = awaited_open(task, owner, sid);
            if (!ticket) return kIOReturnBusy;
            out[0] = ticket;
            args.scalarOutputCount = 1;
            return kIOReturnSuccess;
        }
        case Action::Swapped:
            out[0] = awaited_swapped(task, owner, cmd.value);
            args.scalarOutputCount = 1;
            return kIOReturnSuccess;
        case Action::Close: {
            int32_t swap = kIOReturnSuccess;
            return awaited_close(task, owner, sid, cmd.value, swap) ? swap : kIOReturnNotFound;
        }
        case Action::Display:
            out[0] = direct_display(task, owner, sid);
            args.scalarOutputCount = 1;
            return kIOReturnSuccess;
        case Action::Acquire:
        case Action::Again:
            break;
    }
    ScanoutBuffer buffer;
    mem_zero(&buffer, sizeof(buffer));
    bool lost = false;
    const auto which = cmd.display;
    const auto result = direct_acquire(task, owner, which, sid, cmd.value, cmd.argument, cmd.detail,
                                       buffer, lost, cmd.action == Action::Again);
    if (result == ScanoutResult::kBusy) return kIOReturnBusy;
    if (result != ScanoutResult::kOk) return kIOReturnUnsupported;
    v3d::BoCreateResult mapping{};
    FramebufferDesc fb{};
    (void)fb_snapshot(fb, which);
    const bool mapped = buffer.index == 0
        ? fb.phys_addr == buffer.phys && v3d::map_screen_buffer(which, 0, fb.phys_addr, fb.size, mapping)
        : v3d::map_screen_buffer(which, 1, buffer.phys, buffer.size, mapping);
    if (!mapped) {
        (void)direct_finish(task, owner, which, sid, buffer.index, DirectDraw::failed, 0);
        return kIOReturnNoMemory;
    }
    pectin_scanout_direct_reply(&buffer, lost, mapping.gpu_va, mapping.handle, out);
    args.scalarOutputCount = 15;
    return kIOReturnSuccess;
}

} // namespace pectin::display
