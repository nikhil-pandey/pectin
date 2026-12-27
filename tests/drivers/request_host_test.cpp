#include "request.hpp"
#include <cassert>
#include <cstdio>
#include <initializer_list>

using namespace pectin;

// Buffers that answer getPhysicalSegment through their own vtable, with the kernel's rule for the
// classes that wrap others: without kIOMemoryMapperNone they panic.
struct pectin::IOMemoryDescriptor {
    void *const *methods;
    IOMemoryDescriptor *parent;
    uint64_t start, length;
};
using Buffer = IOMemoryDescriptor;

constexpr uint64_t page = 16384, base = 0x40000000;
static unsigned wrapped;

static uint64_t ask(Buffer *b, uint64_t offset, uint64_t *length, uint32_t options) {
    return reinterpret_cast<decltype(&ask)>(b->methods[kpi::kSlotMdGetPhysicalSegment])(b, offset, length, options);
}

// Every second physical page belongs to the buffer, so no two of its pages are contiguous.
static uint64_t general(Buffer *b, uint64_t offset, uint64_t *length, uint32_t) {
    *length = 0;
    if (offset >= b->length) return 0;
    const uint64_t at = b->start + offset, left = b->length - offset, room = page - at % page;
    *length = left < room ? left : room;
    return base + at / page * 2 * page + at % page;
}

static uint64_t sub(Buffer *b, uint64_t offset, uint64_t *length, uint32_t options) {
    assert(options & 0x800u);
    ++wrapped;
    *length = 0;
    if (offset >= b->length) return 0;
    const uint64_t address = ask(b->parent, b->start + offset, length, options);
    if (*length > b->length - offset) *length = b->length - offset;
    return address;
}

// Walk a transfer the way both drivers do, and compare each byte range with the original buffer.
static void walk(Buffer &buffer, Buffer &original, uint64_t start) {
    uint64_t offset = 0;
    while (offset < buffer.length) {
        uint64_t length = 0, expected = 0;
        const auto address = storage::segment(&buffer, offset, &length);
        assert(address && length && length <= buffer.length - offset);
        assert(address == general(&original, start + offset, &expected, 0) && length <= expected);
        offset += length;
    }
    assert(offset == buffer.length);
    uint64_t length = 1;
    assert(!storage::segment(&buffer, offset, &length) && !length);
}

// A read may own only whole cache lines. A write may start at any address that the controllers accept.
static void addresses() {
    for (uint64_t start = base; start < base + 4096; ++start) {
        for (uint64_t bytes : {512, 4096, 512 * 1024}) {
            const bool shares_a_line = start % 64 || (start + bytes) % 64;
            assert(storage::direct(start, false) == !shares_a_line);
        }
        assert(storage::direct(start, true) == (start % 4 == 0));
    }
}

int main() {
    addresses();
    static void *general_methods[kpi::kSlotMdGetPhysicalSegment + 1], *sub_methods[kpi::kSlotMdGetPhysicalSegment + 1];
    general_methods[kpi::kSlotMdGetPhysicalSegment] = reinterpret_cast<void *>(general);
    sub_methods[kpi::kSlotMdGetPhysicalSegment] = reinterpret_cast<void *>(sub);

    constexpr uint64_t limit = 512 * 1024;
    for (uint64_t start : {uint64_t(0), uint64_t(512), page - 512}) {
        Buffer whole{general_methods, nullptr, start, 4 * limit};
        walk(whole, whole, 0);
        assert(!wrapped);
        // A 2 MiB request split at the SD driver's limit.
        for (uint64_t at = 0; at < whole.length; at += limit) {
            Buffer part{sub_methods, &whole, at, limit};
            walk(part, whole, at);
        }
        // Clipped at the end of the disk, then split.
        Buffer clipped{sub_methods, &whole, 0, limit + 3 * 512};
        walk(clipped, whole, 0);
        Buffer rest{sub_methods, &clipped, limit, 3 * 512};
        walk(rest, whole, limit);
        assert(wrapped);
        wrapped = 0;
    }
    puts("PASS segments of whole, split and clipped request buffers, and addresses for direct transfers");
}
