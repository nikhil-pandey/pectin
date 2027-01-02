// Native framebuffer mappings, counters and callbacks.
// The portable scanout cases live in crates/driver-display/src/scanout/tests.
#include "software_frame.hpp"
#include "swap.hpp"
#include "display_bcm2712.hpp"
#include <cassert>
#include <cstdio>
#include <cstring>
#include <initializer_list>

using namespace pectin::display::scanout;

static void conversion_history() {
    pectin::display::ConversionHistory history{};
    history.copy_attempt(true);
    assert(history.acquire());     // cold even after a rejection
    history.copy_attempt(true);
    history.copy_attempt(true);
    assert(!history.acquire());    // nothing wrote either buffer
    history.copy_attempt(false);
    history.copy_attempt(true);
    assert(history.acquire());     // cannot undo a real overwrite
    history.copy_attempt(false);
    history.failed();
    assert(history.acquire());
    history.failed();
    history.copy_attempt(true);
    assert(history.acquire());     // a failed direct draw still matters
    history.expire();
    history.copy_attempt(true);
    assert(history.acquire() && !history.acquire());
    history.supersede();
    assert(!history.acquire());
    const auto stats = history.snapshot();
    assert(stats.rejected == 6 && stats.copies == 2);
    assert(stats.failures == 2 && stats.expired == 1 && stats.superseded == 1);
}

// During a fade the desktop is drawn again and again, and gives way whenever macOS draws.
static void redraw_gives_way() {
    using pectin::display::DirectDraw;
    pectin::display::ConversionHistory history{};
    assert(history.acquire());
    history.finish(true, DirectDraw::drawn);
    for (unsigned i = 0; i < 200; ++i) {
        assert(!history.acquire());
        history.finish(i % 7 != 0, DirectDraw::untouched);
    }
    assert(!history.acquire() && !history.snapshot().failures);   // macOS goes on where it was
    history.finish(true, DirectDraw::failed);                     // the GPU got a job
    assert(history.acquire() && history.snapshot().failures == 1);
    history.finish(false, DirectDraw::drawn);                     // drawn, but the buffer was taken back
    assert(history.acquire() && history.snapshot().failures == 2);
    puts("PASS a redraw that gives way to macOS leaves the buffers' history alone");
}

static void swap_timing() {
    using namespace pectin::display;
    ConversionHistory history{};
    history.acquire();
    history.held_swap(false);
    history.held_swap(true);
    history.held_swap(true);
    history.supersede();
    assert(!history.acquire());
    history.supersede();
    for (auto reason : {CopyResult::Done, CopyResult::Fault, CopyResult::InvalidTarget,
                        CopyResult::NoSurface, CopyResult::Unsupported, CopyResult::NoConversion,
                        CopyResult::Mapping})
        history.stats.rejection.record(reason, 2, 3, {7, 5}, 25);
    auto s = history.snapshot();
    assert(s.early == 2 && s.early_superseded == 1 && s.other_held == 1);
    auto r = s.rejection;
    assert(r.missing == 1 && r.invalid == 1 && r.unsupported == 1 && r.unconverted == 1 && r.mapping == 1);
    assert(r.hardware_us == 35 && r.buffers_us == 25 && r.resolve_us == 65);
    assert(r.present_us == 10 && r.acquire_us == 15);
    history.reject_before_acquire(2, {0, 3}, 41);
    s = history.snapshot();
    assert(s.rejected == 1 && s.rejection.before_acquire == 1 && s.rejection.unconverted == 2);
    assert(s.rejection.acquire_us == 15 && s.rejection.resolve_us == 103);
    assert(!history.acquire());
}

// Canvas writes both 64-bit pairs and single 32-bit pixels. Keep the backing
// storage byte-addressable and read each pixel without aliasing either store.
template <unsigned Count>
struct alignas(8) Framebuffer {
    uint8_t bytes[Count * sizeof(uint32_t)]{};

    uint32_t operator[](unsigned index) const {
        uint32_t pixel;
        std::memcpy(&pixel, bytes + index * sizeof(pixel), sizeof(pixel));
        return pixel;
    }
};

static void software_frame() {
    uint32_t request[0x108 / 4]{};
    request[0xd8 / 4] = 0x80000007;
    request[0xdc / 4] = 2;
    request[0xe0 / 4] = 0xff123456;
    request[0x54 / 4] = 19;
    request[0x58 / 4] = 20;
    request[0x5c / 4] = 21;
    request[0xa8 / 4] = 1;
    request[0xb0 / 4] = 2;
    request[0xb4 / 4] = 1;
    request[0x80 / 4] = 1;
    request[0x88 / 4] = 1;
    request[0x8c / 4] = 1;
    assert(!SoftwareFrame(request, 0x107, 0).count);
    assert(!SoftwareFrame(request, 0x6e0, 0).count);
    SoftwareFrame frame(request, sizeof request, 0);
    assert(frame.count == 2 && frame.planes[0].surface == 19);
    assert(frame.planes[1].surface == 21 && frame.planes[1].slot == 2);
    Framebuffer<10> out;
    Canvas target{out.bytes, 4, 2, 20};
    const uint32_t pixels[] = {0x11334455, 0x80112233};
    Image image{reinterpret_cast<const uint8_t *>(pixels), 2, 1, 8, 8};
    auto base = frame.planes[0];
    base.destination.x = -1;
    assert(!frame.paint(target, base, image));
    base.destination.x = 3;
    assert(!frame.paint(target, base, image));
    image.bytes = 7;
    assert(!frame.paint(target, frame.planes[0], image));
    assert(!frame.painted);
    for (auto v : out.bytes) assert(v == 0);
    image.bytes = 8;
    assert(frame.paint(target, frame.planes[0], image) && frame.painted);
    assert(out[0] == 0xff563412 && out[1] == 0xff334455 && out[2] == 0xff112233);
    assert(out[5] == out[0] && out[8] == out[0] && !out[4] && !out[9]);
    assert(frame.paint(target, frame.planes[1], image));
    // Premultiplied 0x80112233 over 0xff334455 retains 127/255 of the background.
    assert(out[1] == 0xff2a445d && !out[4] && !out[9]);
    request[0xd8 / 4] = request[0xdc / 4] = 1;
    assert(!SoftwareFrame(request, sizeof request, 1).count);
    request[0x104 / 4] = 8;
    SoftwareFrame mode8(request, sizeof request, 5);
    assert(mode8.count == 1 && mode8.background == 5);
    request[0x54 / 4] = 0;
    assert(!SoftwareFrame(request, sizeof request, 5).count);
}

static void observations() {
    pectin::display::ScanoutStats counters{};
    counters.settle(true);  // no pending primary change
    counters.arm();
    counters.settle(true);
    counters.settle(true);  // second poll of the same list
    assert(counters.armed == 1 && counters.confirmed == 1 && !counters.uncertain);
    counters.arm();
    counters.settle();      // time elapsed without an observed latch
    counters.arm();
    counters.arm();         // a mode transition invalidates outstanding work
    counters.settle(true);
    assert(counters.armed == 4 && counters.confirmed == 2 && counters.uncertain == 2);
}

int main() {
    redraw_gives_way();
    swap_timing();
    software_frame();
    observations();
    conversion_history();
    Framebuffer<16> framebuffer;
    const Canvas target{framebuffer.bytes, 5, 2, 32};
    target.clear(0xcc112233);
    for (unsigned i = 0; i < 16; ++i)
        assert(framebuffer[i] == ((i % 8) < 4 ? 0xcc332211 : 0));
    const uint32_t pixels[] = {1, 2, 3, 4, 5, 6};
    alignas(8) uint8_t source[sizeof(pixels)];
    std::memcpy(source, pixels, sizeof(pixels));
    const Image image{source, 5, 1, 24, 24};
    target.draw(image, {0, 0, 5, 1}, {0, 0, 5, 1}, true);
    for (unsigned i = 0; i < 5; i++) assert(framebuffer[i] == (pixels[i] | 0xff000000));
    target.draw(image, {1, 0, 2, 1}, {1, 1, 4, 1}, true);
    assert(framebuffer[9] == 0xff000002 && framebuffer[10] == 0xff000002);
    assert(framebuffer[11] == 0xff000003 && framebuffer[12] == 0xff000003);
    assert(framebuffer[13] == 0);
    target.draw(image, {0, 0, 3, 1}, {1, 1, 3, 1}, true);
    assert(framebuffer[9] == 0xff000001 && framebuffer[10] == 0xff000002);
    target.draw(image, {0, 0, 1, 1}, {INT32_MAX, 0, 1, 1}, true);
    target.draw(image, {1, 0, 4, 1}, {2, 0, 4, 1}, true);
    Image truncated = image;
    truncated.bytes--;
    target.draw(truncated, {1, 0, 1, 1}, {0, 0, 1, 1}, true);
    for (unsigned i = 0; i < 5; i++) assert(framebuffer[i] == (pixels[i] | 0xff000000));
    puts("PASS native framebuffer sampling, opaque spans, bounds and odd-width clears");
}
