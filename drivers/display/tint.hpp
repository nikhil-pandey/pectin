// SPDX-License-Identifier: MIT
#pragma once
#include "../../crates/driver-display/native/scanout_policy.hpp"

#include <stdint.h>

// The colors that macOS gives a whole display: Night Shift, and in Accessibility the Color Filters, the display contrast
// and Invert Colors.
namespace pectin::display::tint {

// Rows for red, green and blue out, signed 32.32. It applies to linear light.
struct Matrix {
    static constexpr int64_t one = 1ll << 32;
    int64_t m[9];

    static constexpr Matrix identity() noexcept { return {{one, 0, 0, 0, one, 0, 0, 0, one}}; }

    constexpr bool operator==(const Matrix &other) const noexcept {
        for (unsigned i = 0; i < 9; ++i)
            if (m[i] != other.m[i]) return false;
        return true;
    }
};

// 26B131 names this place in the color pipeline for the matrix of the whole display.
inline constexpr uint64_t location = 9;

enum class Request { bad, zero, set };

// IOMobileFramebufferSetMatrix, which carries Night Shift.
inline Request read(uint64_t where, const void *data, uint32_t bytes, Matrix &out) noexcept {
    if (where != location || !data || bytes != sizeof(out.m)) return Request::bad;
    Matrix next;
    __builtin_memcpy(next.m, data, sizeof(next.m));
    const auto request = Request(pectin_scanout_matrix(where, &next));
    if (request != Request::set) return request;
    out = next;
    return Request::set;
}

// IOMobileFramebufferSwapSetColorMatrix, which carries the Color Filters.
struct Filter {
    uint8_t none, unused[7];               // 1: no matrix
    int64_t before[3];                     // added to the colors before and after the matrix, always zero in 26B131
    int64_t m[9];
    int64_t behind[3];
    uint32_t where, option;                // 2 is the only location that 26B131 names
};
static_assert(sizeof(Filter) == 0x88 && __builtin_offsetof(Filter, m) == 0x20 && __builtin_offsetof(Filter, where) == 0x80);

inline Request read_filter(const void *data, uint32_t bytes, Matrix &out) noexcept {
    Filter filter;
    if (!data || bytes != sizeof(filter)) return Request::bad;
    __builtin_memcpy(&filter, data, sizeof(filter));
    const auto request = Request(pectin_scanout_filter(&filter));
    if (request == Request::set) __builtin_memcpy(out.m, filter.m, sizeof(out.m));
    return request;
}

// IOMobileFramebufferSetContrast: a float from 0 to 1, here 16.16. The kernel has no floating point.
inline bool read_contrast(const void *data, uint32_t bytes, uint32_t &out) noexcept {
    uint32_t bits;
    if (!data || bytes != sizeof(bits)) return false;
    __builtin_memcpy(&bits, data, sizeof(bits));
    return pectin_scanout_contrast(bits, &out);
}

// Everything that changes the picture of one display. Contrast and inversion work on the sRGB signal and come first.
struct Colors {
    Matrix matrix;
    uint32_t contrast;
    bool inverted;

    constexpr Colors(const Matrix &from = Matrix::identity(), uint32_t level = 0, bool invert = false) noexcept
        : matrix(from), contrast(level), inverted(invert) {}
};

// The same for the pointer, which the CPU draws: 16.16 on light from 0 to 65535.
struct Light {
    int32_t m[9] = {65536, 0, 0, 0, 65536, 0, 0, 0, 65536};
    uint32_t contrast = 0;
    bool inverted = false, on = false;

    constexpr Light() noexcept = default;
    explicit Light(const Colors &from) noexcept { pectin_scanout_light(&from, this); }
};

struct DisplayTint {
    Matrix from[2] = {Matrix::identity(), Matrix::identity()};   // by Source
    uintptr_t client = 0;                                        // sent the last of them
    Colors colors;                                               // all together
    uint32_t id = 0;
    uint32_t surface = 0, shown = 0;   // on the screen, 0: nothing that can be drawn again
    uint32_t change = 0;               // counts the matrices, as the identity always has the same number
    uint64_t since = 0;                // the picture has had an old matrix from then on
};

// Which matrix each display should have, and which one its picture was made with. macOS changes the matrix without
// drawing a still desktop again, so WindowServer's Metal driver waits here and does that. A number stands for a
// matrix with its contrast and inversion. Displays with the same ones share it, as a mirrored picture is converted once.
// 0 changes nothing.
struct Displays {
    static constexpr uint32_t none = 2;
    enum Source { night_shift, filter, contrast, inversion, gone };

    DisplayTint display[2];
    uint32_t issued = 0;

    // One of the two sources has a new matrix. macOS filters first and then applies Night Shift.
    bool give(uint32_t which, Source source, const Matrix &matrix, uintptr_t client, uint64_t now) noexcept {
        return pectin_scanout_give_matrix(this, which, uint32_t(source), &matrix, client, now);
    }

    // The contrast as 16.16, or whether the colors are inverted.
    bool give(uint32_t which, Source source, uint32_t value, uintptr_t client, uint64_t now) noexcept {
        return pectin_scanout_give_tone(this, which, uint32_t(source), value, client, now);
    }

    // The colors go with the client that sent them. A new WindowServer assumes a display without any and sends
    // nothing until one changes.
    bool leave(uint32_t which, uintptr_t client, uint64_t now) noexcept {
        return pectin_scanout_leave(this, which, client, now);
    }

    void show(uint32_t which, uint32_t surface, uint32_t id, uint64_t now) noexcept {
        pectin_scanout_show(&display[which], surface, id, now);
    }

    // The surface has a new picture that waits for its swap.
    void drawn(uint32_t surface) noexcept {
        pectin_scanout_drawn(this, surface);
    }

    // The next display to draw again. `soon`: one that has to wait for macOS. One that is off waits for the event that
    // turns it on. A caller that could not draw a display after some change passes that as `given_up`.
    template<class On, class Busy>
    uint32_t next(const uint32_t (&given_up)[2], uint64_t now, bool &soon, On on, Busy busy) const noexcept {
        soon = false;
        for (uint32_t i = 0; i < 2; ++i) {
            const auto candidate = pectin_scanout_candidate(&display[i], given_up[i], now);
            if (!candidate || !on(i)) continue;
            if (candidate == 2 && !busy(i)) return i;
            soon = true;
        }
        return none;
    }
};

// May the back buffer be taken for that? Never from a picture that macOS draws or has prepared.
inline bool free(uint32_t state, uint64_t age_us) noexcept {
    return pectin_scanout_free(state, age_us);
}

// A picture that has no swap: the same surface drawn again with another matrix.
struct Again {
    bool drawing = false;
    uint32_t swapped = 0;   // another surface's swap came meanwhile and is carried out afterwards

    void begin(bool again) noexcept { *this = {again, 0}; }
    // state 1: the driver is still at it. A swap now would write to the same buffer.
    bool waits(uint32_t state, uint64_t age_us) const noexcept {
        return pectin_scanout_waits(this, state, age_us);
    }
    void swap(uint32_t surface, uint32_t own) noexcept { pectin_scanout_swap(this, surface, own); }
    uint32_t end() noexcept { return pectin_scanout_end(this); }
};

enum class Wait { found, closed, interrupted };

// The caller holds the lock that sleep() gives up. sleep(soon) returns false if the thread was interrupted.
template<class Owned, class On, class Busy, class Now, class Sleep>
Wait wait(const Displays &displays, const uint32_t (&given_up)[2], uint32_t &which, Owned owned, On on, Busy busy,
          Now now, Sleep sleep) noexcept {
    for (;;) {
        if (!owned()) return Wait::closed;
        bool soon;
        which = displays.next(given_up, now(), soon, on, busy);
        if (which != Displays::none) return Wait::found;
        if (!sleep(soon)) return Wait::interrupted;
    }
}

static_assert(sizeof(Matrix) == 72 && alignof(Matrix) == 8 && alignof(Filter) == 8);
static_assert(sizeof(Colors) == 80 && alignof(Colors) == 8);
static_assert(offsetof(Colors, contrast) == 72 && offsetof(Colors, inverted) == 76);
static_assert(sizeof(Light) == 44 && alignof(Light) == 4);
static_assert(offsetof(Light, contrast) == 36 && offsetof(Light, inverted) == 40 && offsetof(Light, on) == 41);
static_assert(sizeof(DisplayTint) == 256 && alignof(DisplayTint) == 8);
static_assert(offsetof(DisplayTint, client) == 144 && offsetof(DisplayTint, colors) == 152);
static_assert(offsetof(DisplayTint, id) == 232 && offsetof(DisplayTint, since) == 248);
static_assert(sizeof(Displays) == 520 && offsetof(Displays, issued) == 512);
static_assert(sizeof(Again) == 8 && offsetof(Again, swapped) == 4);

} // namespace pectin::display::tint
