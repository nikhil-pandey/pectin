#pragma once
#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/scanout_policy.hpp"
#endif

#include <stdint.h>

namespace pectin::display {

// XNU draws the text of a verbose boot straight into the framebuffer. It
// keeps a copy of the characters, sized when it acquires the screen, and
// draws only what changes. On a new framebuffer it has to acquire it again,
// or old text stays and columns past the old width are never cleared. It
// also draws over the desktop until it is told to release the screen.
// The request is IOPlatformExpert::setConsoleInfo with a kPE operation.
struct TextConsole {
    enum Operation : uint32_t { TextMode = 2, AcquireScreen = 4, ReleaseScreen = 5 };

    bool drawing = false;

    template <class Video, class Request>
    void move(Video *video, Request &&request) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        ConsoleMove move;
        pectin_scanout_console(&move);
        request(nullptr, Operation(move.release));
        request(video, Operation(move.text_mode));
        request(nullptr, Operation(move.acquire));
#else
        request(nullptr, ReleaseScreen);
        request(video, TextMode);
        request(nullptr, AcquireScreen);   // clears the screen
#endif
        __atomic_store_n(&drawing, true, __ATOMIC_RELEASE);
    }

    // WindowServer shows its first picture. Later calls do nothing.
    template <class Request>
    void stop(Request &&request) noexcept {
        if (!__atomic_load_n(&drawing, __ATOMIC_ACQUIRE)) return;
        if (__atomic_exchange_n(&drawing, false, __ATOMIC_ACQ_REL)) request(nullptr, ReleaseScreen);
    }
};

} // namespace pectin::display
