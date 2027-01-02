#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Private storage borrowed from PectinV3DHeap while its lock is held.
 * The heap starts zeroed and owns its span allocation through destruction. */
struct rv_span;
typedef struct {
    struct rv_span *spans;
    size_t count, capacity, used;
} PectinHeapRanges;

typedef struct {
    size_t offset, length;
    uint32_t address;
    bool valid;
} PectinHeapBuffer;

/* Keep the existing Objective-C heap ivar layout and oldest-first entry order. */
enum { rv_heap_cache_max = 256 };
struct rv_heap_mem {
    uint64_t bytes, map;
    uint32_t handle, va;
    uint8_t cpu_dirty, needs_cpu_sync;
    uint32_t width, height, format;
    uint64_t gen;
    uint32_t before;
};

struct rv_heap_cache {
    struct rv_heap_mem entry[rv_heap_cache_max];
    uint32_t count;
    uint64_t bytes, used, peak;
    uint32_t last;
};

typedef struct {
    uint64_t bytes;
    size_t width, height, format, levels;
} PectinHeapTexture;

typedef enum : uint32_t {
    PectinHeapReject, PectinHeapKeep, PectinHeapEvict,
} PectinHeapAction;

_Static_assert(sizeof(PectinHeapRanges) == 32 && _Alignof(PectinHeapRanges) == 8 &&
               offsetof(PectinHeapRanges, spans) == 0 && offsetof(PectinHeapRanges, count) == 8 &&
               offsetof(PectinHeapRanges, capacity) == 16 && offsetof(PectinHeapRanges, used) == 24, "heap ranges");
_Static_assert(sizeof(PectinHeapBuffer) == 24 && _Alignof(PectinHeapBuffer) == 8 &&
               offsetof(PectinHeapBuffer, offset) == 0 && offsetof(PectinHeapBuffer, length) == 8 &&
               offsetof(PectinHeapBuffer, address) == 16 && offsetof(PectinHeapBuffer, valid) == 20, "heap buffer");
_Static_assert(sizeof(MTLSizeAndAlign) == 16 && _Alignof(MTLSizeAndAlign) == 8 &&
               offsetof(MTLSizeAndAlign, size) == 0 && offsetof(MTLSizeAndAlign, align) == 8, "heap size");
_Static_assert(sizeof(struct rv_heap_mem) == 56 && _Alignof(struct rv_heap_mem) == 8 &&
               offsetof(struct rv_heap_mem, bytes) == 0 && offsetof(struct rv_heap_mem, map) == 8 &&
               offsetof(struct rv_heap_mem, handle) == 16 && offsetof(struct rv_heap_mem, va) == 20 &&
               offsetof(struct rv_heap_mem, cpu_dirty) == 24 && offsetof(struct rv_heap_mem, needs_cpu_sync) == 25 &&
               offsetof(struct rv_heap_mem, width) == 28 && offsetof(struct rv_heap_mem, height) == 32 &&
               offsetof(struct rv_heap_mem, format) == 36 && offsetof(struct rv_heap_mem, gen) == 40 &&
               offsetof(struct rv_heap_mem, before) == 48, "heap memory");
_Static_assert(sizeof(struct rv_heap_cache) == 14376 && _Alignof(struct rv_heap_cache) == 8 &&
               offsetof(struct rv_heap_cache, entry) == 0 && offsetof(struct rv_heap_cache, count) == 14336 &&
               offsetof(struct rv_heap_cache, bytes) == 14344 && offsetof(struct rv_heap_cache, used) == 14352 &&
               offsetof(struct rv_heap_cache, peak) == 14360 && offsetof(struct rv_heap_cache, last) == 14368, "heap cache");
_Static_assert(sizeof(PectinHeapTexture) == 40 && _Alignof(PectinHeapTexture) == 8 &&
               offsetof(PectinHeapTexture, bytes) == 0 && offsetof(PectinHeapTexture, width) == 8 &&
               offsetof(PectinHeapTexture, height) == 16 && offsetof(PectinHeapTexture, format) == 24 &&
               offsetof(PectinHeapTexture, levels) == 32 && sizeof(PectinHeapAction) == 4, "heap texture");

PectinHeapBuffer pectin_metal_heap_reserve(PectinHeapRanges *, size_t size, uint32_t base,
                                            size_t length, bool placed, size_t offset);
void pectin_metal_heap_release(PectinHeapRanges *, size_t offset);
size_t pectin_metal_heap_available(PectinHeapRanges, size_t size, size_t alignment);
MTLSizeAndAlign pectin_metal_heap_size(bool texture, size_t width_or_length, size_t height);

uint32_t pectin_metal_heap_account(struct rv_heap_cache *, uint64_t bytes, uint32_t handle, bool acquire);
bool pectin_metal_heap_reuse(struct rv_heap_cache *, PectinHeapTexture, struct rv_heap_mem *);
PectinHeapAction pectin_metal_heap_keep(struct rv_heap_cache *, uint64_t size, struct rv_heap_mem,
                                        struct rv_heap_mem *evicted);
size_t pectin_metal_heap_drain(struct rv_heap_cache *, struct rv_heap_mem out[rv_heap_cache_max]);
