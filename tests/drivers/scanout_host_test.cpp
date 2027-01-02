// Native display ABI, wire records, pixel mappings, counters and callbacks.
// The portable scanout cases live in crates/driver-display/src/scanout/tests.
#include "software_frame.hpp"
#include "cursor.hpp"
#include "hvs_plane.hpp"
#include "swap.hpp"
#include "display_bcm2712.hpp"
#include "text_console.hpp"
#include <cassert>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <initializer_list>

using namespace pectin::display::scanout;

static void underscan() {
    using namespace pectin::display;
    // Pass the centered inset through both the rectangle and plane interfaces.
    const auto small = hvs::inset({96, 54, 1728, 972}, 1920, 1080);
    assert(small.width == 1728);

    const uint32_t base[] = {0x490cc007u, 0, 0xfff0u, (1079u << 16) | 1919u, 0, 0x1000801, 0xabc00000, 7680};
    const hvs::Desktop native(base, {}, 1920, 1080, 0, 0x6c0, small);
    assert(native.size == 18 && native.words[1] == (54u << 16 | 96));
    assert(native.words[3] == (971u << 16 | 1727) && native.words[4] == base[3] && native.words[8] == 7680);
}

static void cursor_plane() {
    using namespace pectin::display::cursor;
    static_assert(banks * bank_bytes == 192 * 1024);
    uint32_t record[0x6e0 / 4]{};
    // The surface and rectangle arrays of a swap record end at the update mask.
    static_assert(0x9c + 4 * (layer + 1) == 0xac && 0x10c + 16 * (layer + 1) == 0x14c);
    record[0x14c / 4] = mask;
    record[0xa8 / 4] = 37;
    record[0xdc / 4] = 1;
    record[0xe4 / 4] = 4;
    record[0xe8 / 4] = 2;
    record[0x13c / 4] = uint32_t(-2);
    record[0x140 / 4] = 7;
    record[0x144 / 4] = 4;
    record[0x148 / 4] = 2;
    const auto frame = Update::read(record);
    assert(frame.surface == 37 && frame.destination.x == -2);
    record[0x150 / 4] = mask;
    assert(!Update::read(record).surface);

    uint32_t raw[12] = {99, 0, 0, 0x80665544, 0xff446688, 0, 99, 0, 4, 5, 0xff000006, 0};
    Image src{reinterpret_cast<uint8_t *>(raw), 5, 2, 24, sizeof(raw)};
    constexpr uint32_t bgra = 0x42475241;
    assert(frame.accepts(src, bgra) && !frame.accepts(src, 0));
    static uint32_t pixels[bank_bytes / sizeof(uint32_t)]{};
    uint32_t shadow[source_side * source_side]{};
    Snapshot cache{shadow};
    assert(cache.refresh(frame, src) == Snapshot::bitmap);
    assert(cache.refresh(frame, src) == Snapshot::unchanged);
    auto move = frame;
    move.destination.x += 8;
    assert(cache.refresh(move, src) == Snapshot::geometry);
    cache.upload(pixels, 0);
    assert(!pixels[0] && !pixels[1] && pixels[2] == 0x80332b22 && pixels[16+3] == 0xff000006);
    raw[3] = 0xff000007; // same surface, new frame
    assert(cache.refresh(move, src) == Snapshot::bitmap);
    cache.upload(pixels, 0);
    assert(pixels[2] == 0xff000007);
    src.bytes = 43;
    assert(!frame.accepts(src, bgra));
    src.bytes = sizeof(raw);
    src.pitch = 16;
    assert(!frame.accepts(src, bgra));
    const auto place = [](Rect r) {
        return Plane({nullptr, r, r.width, r.height}, 10, 8, 0, 0x490cc007, 0, 0x690);
    };
    const auto pos = place(frame.destination);
    assert(pos.size == 9 && pos.words[0] == 0x4900c007);
    assert(pos.words[6] == 8 && pos.words[1] == (7u << 16) && pos.words[3] == 1);
    for (int n : {64, 65, 128}) {
        Update size{37, {0, 0, n, n}, {0, 0, n, n}};
        Image all{reinterpret_cast<uint8_t *>(pixels), 128, 128, 512, source_bytes};
        assert(size.accepts(all, bgra));
        const auto end = (n-1) * 128 + n-1;
        pixels[end] = 0xff3377aa;
        assert(cache.refresh(size, all) == Snapshot::bitmap);
        pixels[end] = 0;
        cache.upload(pixels, 0);
        assert(pixels[(n-1) * (row_bytes(n)/4) + n-1] == 0xff3377aa);
    }
    // Same 128px surface on a 1080p output with multiple logical modes.
    uint32_t pattern[128 * 128]{};
    for (unsigned y = 0; y < 128; ++y) for (unsigned x = 0; x < 128; ++x)
        pattern[y * 128 + x] = 0xff000000u | (2 * y << 8) | (2 * x);
    Image full{reinterpret_cast<uint8_t *>(pattern), 128, 128, 512, sizeof(pattern)};
    Update oversized{37, {0, 0, 129, 128}, {0, 0, 128, 128}};
    Image large{reinterpret_cast<uint8_t *>(pixels), 129, 128, 576, bank_bytes};
    assert(!oversized.accepts(large, bgra));
    bool first = true;
    for (int n : {128, 192, 230, 256, 512, 64, 128}) {
        Update size{37, {0, 0, 128, 128}, {-3, -7, n, n}};
        assert(size.accepts(full, bgra));
        const auto change = cache.refresh(size, full);
        assert(change == (first ? Snapshot::bitmap : Snapshot::geometry));
        if (first) cache.upload(pixels, 0);
        first = false;
        for (unsigned i = 0; i < 128 * 128; ++i) assert(pixels[i] == pattern[i]);
        size.destination.x = 50;
        assert(cache.refresh(size, full) == Snapshot::geometry);
        assert(cache.refresh(size, full) == Snapshot::unchanged);
        size.destination.width = 513;
        assert(!size.accepts(full, bgra));
        size.destination = {0, 0, 128, 513};
        assert(!size.accepts(full, bgra));
    }
    puts("PASS native cursor swaps, alpha, image reuse, storage bounds and clipping");
}

static void receipts() {
    using pectin::display::SwapReceipts;
    SwapReceipts client{};
    constexpr uint64_t poll = 0x80000001ULL;
    assert(!client.ready(0, 1) && !client.ready(0, poll));
    assert(client.begin() == 1 && !client.begin());
    assert(!client.claim(0) && !client.claim(2) && !client.claim(0x100000001ULL));
    assert(client.claim(1));
    client.complete(1);
    assert(client.ready(1, 1) && !client.ready(0x100000001ULL, poll));
    assert(!client.ready(1, 0x100000001ULL));
    assert(!client.claim(1));
    assert(client.begin() == 2 && !client.claim(1) && client.claim(2)); // cancel
    assert(!client.ready(2, poll) && client.ready(1, poll));
    assert(client.begin() == 3 && client.claim(3));
    client.complete(3);
    assert(!client.ready(1, 1) && client.ready(1, 0x80000000ULL));
    for (unsigned i = 4; i <= 18; ++i) {
        assert(client.begin() == i);
        client.cancel_all();
        assert(!client.ready(i, poll));
    }
    assert(client.ready(3, poll) && !client.ready(1, poll));
    assert(client.begin() == 19);
    assert(!client.ready(3, poll) && client.ready(3, 1));
}

static void awaited_swaps() {
    uint32_t swapped = 1;
    // Each display's swap is remembered, and carried out for that display only.
    pectin::display::AwaitedSwaps two{};
    const auto one = two.open(3), other = two.open(4), mirrored = two.open(5);
    assert(!two.displays(3) && two.defer(3) && two.defer(4, 1) && two.defer(5) && two.defer(5, 1));
    assert(two.displays(3) == 1 && two.displays(4) == 2 && two.displays(5) == 3 && !two.displays(9));
    const auto newer = two.open(3);
    assert(two.displays(3) == 1 && !two.waiting(newer));   // the oldest picture is drawn first
    assert(two.close(one, swapped) && swapped == 1 && !two.displays(3));
    assert(two.close(other, swapped) && swapped == 2);
    assert(two.close(mirrored, swapped) && swapped == 3);
    assert(two.close(newer, swapped) && !swapped);
}

// The native adapter still copies the three IOMobileFramebuffer payloads and
// writes the cursor through a volatile mapping. Rust tests the color arithmetic.
static void color_buffers() {
    using namespace pectin::display;
    using namespace pectin::display::tint;
    const Matrix one = Matrix::identity();
    Matrix out = one;
    int64_t sent[9]{};
    assert(read(9, sent, sizeof(sent), out) == Request::zero && out == one);
    constexpr double warm[] = {0.6756, 0.2876, 0.0368, -0.0138, 0.4278, 0.0033, -0.0178, -0.0574, 0.1696};
    for (unsigned i = 0; i < 9; ++i) sent[i] = static_cast<int64_t>(warm[i] * 4294967296.0);
    for (uint32_t bytes : {0u, 36u, 71u, 73u, 144u}) assert(read(9, sent, bytes, out) == Request::bad);
    assert(read(8, sent, sizeof(sent), out) == Request::bad && read(9, nullptr, sizeof(sent), out) == Request::bad);
    assert(out == one);
    assert(read(9, sent, sizeof(sent), out) == Request::set && !std::memcmp(out.m, sent, sizeof(sent)) && out.m[3] < 0);
    constexpr int64_t largest = int64_t{16} << 32;
    for (int64_t far : {INT64_MAX, INT64_MIN, largest + 1, -largest - 1}) {
        int64_t bad[9]{far};
        assert(read(9, bad, sizeof(bad), out) == Request::bad && !std::memcmp(out.m, sent, sizeof(sent)));
    }
    assert(read(9, one.m, sizeof(one.m), out) == Request::set && out == one && !Light(out).on);

    constexpr double gray[] = {0.3, 0.59, 0.11};
    Matrix grayscale;
    for (unsigned i = 0; i < 9; ++i) grayscale.m[i] = static_cast<int64_t>(gray[i % 3] * 4294967296.0);
    Filter filter{};
    std::memcpy(filter.m, grayscale.m, sizeof(filter.m));
    filter.where = 2;
    uint8_t wire[0x88];
    std::memcpy(wire, &filter, sizeof(wire));
    int64_t first;
    std::memcpy(&first, wire + 0x20, sizeof(first));
    assert(first == grayscale.m[0] && wire[0x80] == 2);
    assert(read_filter(wire, sizeof(wire), out) == Request::set && out == grayscale);
    assert(read_filter(nullptr, sizeof(filter), out) == Request::bad && read_filter(&filter, 0x87, out) == Request::bad);
    const auto refused = [&](auto change) {
        Filter bad = filter;
        change(bad);
        assert(read_filter(&bad, sizeof(bad), out) == Request::bad && out == grayscale);
    };
    refused([](Filter &f) { f.where = 9; });
    refused([](Filter &f) { f.option = 1; });
    refused([](Filter &f) { f.before[2] = 1; });
    refused([](Filter &f) { f.behind[0] = 1; });
    refused([](Filter &f) { f.m[4] = largest + 1; });
    Filter off{};
    off.none = 1;
    off.where = 2;
    assert(read_filter(&off, sizeof(off), out) == Request::set && out == one);

    uint32_t level = 7;
    for (float bad : {-0.5f, 1.0001f, float(INFINITY), float(NAN), -float(NAN)})
        assert(!read_contrast(&bad, sizeof(bad), level) && level == 7);
    float half = 0.5f;
    assert(!read_contrast(&half, 3, level) && !read_contrast(&half, 8, level) && !read_contrast(nullptr, 4, level));

    uint32_t pixel = 0xffffffff, shown = 0;
    cursor::Snapshot pointer{&pixel, {0, 0, 1, 1}, 1, 1};
    pointer.upload(&shown, 0);
    assert(shown == 0xffffffff);
    pointer.upload(&shown, 200);
    // The 200-nit white falls in the PQ table interval centered at 196 nits.
    assert(shown == 0xff939393);
    Matrix blue = one;
    blue.m[8] /= 2;
    pointer.upload(&shown, 0, Light(blue));
    assert(shown == 0xffffffbc);
}

static void display_tints() {
    using namespace pectin::display::tint;
    const auto shade = [](int64_t blue) { auto m = Matrix::identity(); m.m[8] = blue; return m; };
    // These redraw cases start with an identity filter and no contrast or inversion.
    const auto set_matrix = [](Displays &d, uint32_t which, const Matrix &matrix, uint64_t now) {
        return d.give(which, Displays::night_shift, matrix, 0, now);
    };
    constexpr uint32_t any[2] = {~0u, ~0u};
    const auto on = [](uint32_t) { return true; };
    const auto idle = [](uint32_t) { return false; };
    bool soon;
    {
        Displays d;
        assert(!set_matrix(d, 0, Matrix::identity(), 0) && d.next(any, 1000000, soon, on, idle) == Displays::none && !soon);
        d.show(0, 7, 0, 0);
        assert(set_matrix(d, 0, shade(10), 1000) && !set_matrix(d, 0, shade(10), 2000));
        // macOS gets a moment to draw by itself. Its picture then has the new matrix, and nothing is left to do.
        assert(d.next(any, 1000 + 10000 - 1, soon, on, idle) == Displays::none && soon);
        assert(d.next(any, 1000 + 10000, soon, on, idle) == 0);
        d.show(0, 8, d.display[0].id, 5000);
        assert(d.next(any, 1000000, soon, on, idle) == Displays::none && !soon);

        // A slow driver gets only the newest matrix. If that one changed while it was drawing, it has to draw again.
        for (int64_t step = 20; step < 30; ++step) assert(set_matrix(d, 0, shade(step), 1000000));
        assert(d.next(any, 2000000, soon, on, idle) == 0);
        const uint32_t drawn = d.display[0].id;
        assert(set_matrix(d, 0, shade(30), 2000000));
        d.show(0, 8, drawn, 2000100);
        assert(d.next(any, 2100000, soon, on, idle) == 0);
        d.show(0, 8, d.display[0].id, 2100100);
        assert(d.next(any, 3000000, soon, on, idle) == Displays::none);

        // Off: exactly the identity again, which every picture without a conversion has.
        assert(set_matrix(d, 0, Matrix::identity(), 3000000) && d.display[0].id == 0);
        assert(d.next(any, 4000000, soon, on, idle) == 0);
        // It could not be drawn. That holds for this time only: macOS draws the next matrix itself and Night Shift is
        // turned off again.
        const uint32_t gave_up[2] = {d.display[0].change, ~0u};
        assert(d.next(gave_up, 4000000, soon, on, idle) == Displays::none && !soon);
        set_matrix(d, 0, shade(2), 4000000);
        d.show(0, 8, d.display[0].id, 4000000);
        set_matrix(d, 0, Matrix::identity(), 4000000);
        assert(d.next(gave_up, 4100000, soon, on, idle) == 0);
    }
    {   // Two displays: the same matrix has one number, another one its own.
        Displays d;
        d.show(0, 1, 0, 0);
        d.show(1, 2, 0, 0);
        set_matrix(d, 0, shade(5), 0);
        set_matrix(d, 1, shade(5), 0);
        assert(d.display[0].id && d.display[0].id == d.display[1].id);
        set_matrix(d, 1, shade(6), 0);
        assert(d.display[0].id != d.display[1].id);
        assert(d.next(any, 100000, soon, on, [](uint32_t i) { return i == 0; }) == 1 && soon);
        assert(d.next(any, 100000, soon, [](uint32_t i) { return i == 1; }, idle) == 1 && !soon);
        d.show(1, 2, d.display[1].id, 100000);
        assert(d.next(any, 100000, soon, on, idle) == 0);
        // One that is off waits for the event that turns it on, without a timer.
        assert(d.next(any, 100000, soon, [](uint32_t) { return false; }, idle) == Displays::none && !soon);
    }
    {   // The waiting thread: woken by a change, kept off by a picture of macOS, sent home by a closed client.
        Displays d;
        d.show(0, 3, 0, 0);
        uint64_t now = 1000;
        unsigned sleeps = 0;
        bool owner = true, drawing = false;
        uint32_t which = 0;
        const auto clock = [&] { return now; };
        const auto owned = [&] { return owner; };
        const auto busy = [&](uint32_t) { return drawing; };
        assert(wait(d, any, which, owned, on, busy, clock, [&](bool timer) {
            now += 4000;
            if (!sleeps++) { assert(!timer); set_matrix(d, 0, shade(1), now); drawing = true; }
            else assert(timer);
            if (sleeps == 6) drawing = false;
            return true;
        }) == Wait::found && which == 0 && sleeps == 6);
        d.show(0, 3, d.display[0].id, now);
        assert(wait(d, any, which, owned, on, busy, clock, [&](bool timer) { assert(!timer); owner = false; return true; }) == Wait::closed);
        owner = true;
        assert(wait(d, any, which, owned, on, busy, clock, [](bool) { return false; }) == Wait::interrupted);
    }
    // C++ initializes the state before Rust records and returns a pending swap.
    Again again;
    again.begin(true);
    assert(again.drawing && again.waits(1, 0));
    again.swap(4, 3);
    again.swap(5, 3);
    assert(again.end() == 5 && !again.drawing && again.end() == 0);
    again.begin(false);
    assert(!again.drawing && !again.waits(1, 0) && again.end() == 0);
    puts("PASS color matrices of two displays and pictures drawn again for them");
}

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

// A stand-in for XNU's console: what it believes about the screen.
static void text_console() {
    using pectin::display::TextConsole;
    struct Screen { unsigned columns; };
    struct { unsigned columns = 240, cleared = 0; bool acquired = true, enabled = true; } kernel;
    unsigned video = kernel.columns, requests = 0;
    const auto request = [&](Screen *screen, uint32_t operation) {
        ++requests;
        if (screen) video = screen->columns;
        if (operation == TextConsole::ReleaseScreen) kernel.acquired = kernel.enabled = false;
        if (operation == TextConsole::AcquireScreen && !kernel.acquired) {
            kernel.acquired = kernel.enabled = true;
            kernel.columns = video;
            ++kernel.cleared;
        }
    };
    TextConsole console;
    console.stop(request);              // a graphical boot
    assert(!requests && kernel.enabled);
    Screen wide{320}, tall{135};
    console.move(&wide, request);
    assert(kernel.enabled && kernel.columns == 320 && kernel.cleared == 1);
    console.move(&tall, request);       // a second framebuffer before the desktop
    assert(kernel.enabled && kernel.columns == 135 && kernel.cleared == 2);
    console.stop(request);
    assert(!kernel.enabled);
    const auto before = requests;
    console.stop(request);              // every later swap
    assert(requests == before);
}

int main() {
    text_console();
    underscan();
    cursor_plane();
    redraw_gives_way();
    swap_timing();
    software_frame();
    observations();
    conversion_history();
    color_buffers();
    display_tints();
    receipts();
    awaited_swaps();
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
