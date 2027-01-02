// Native framebuffer mappings and callbacks.
// The portable scanout cases live in crates/driver-display/src/scanout/tests.
#include "software_frame.hpp"
#include <cassert>
#include <cstdio>
#include <cstring>

using namespace pectin::display::scanout;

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

int main() {
    software_frame();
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
