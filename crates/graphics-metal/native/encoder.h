#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t element, index;
} PectinMetalArrayElement;

typedef struct {
    size_t offset;
    bool valid;
} PectinMetalRecord;

// A zero width means this selector cannot record the pointer.
typedef struct {
    size_t max_count;
    uint8_t width, count_index;
    bool range, objects;
} PectinMetalPointer;

typedef enum : uint8_t {
    PectinInlineEmpty, PectinInlineLocal, PectinInlineReuse, PectinInlineGrow,
} PectinMetalInlineCopy;

// Defined and checked beside the encoder's geometry helpers.
struct PectinGeometry;

typedef struct {
    int8_t position, texture0, texture1, color;
    uint8_t transform;
} PectinMetalSources;

#ifdef PECTIN_METAL_VERTEX_COMPARISON
typedef struct {
    float position[4], texture0[2], texture1[2], color[4];
    bool valid;
} PectinMetalVertex;
#endif

_Static_assert(sizeof(PectinMetalSources) == 5 && _Alignof(PectinMetalSources) == 1 &&
               offsetof(PectinMetalSources, position) == 0 && offsetof(PectinMetalSources, texture0) == 1 &&
               offsetof(PectinMetalSources, texture1) == 2 && offsetof(PectinMetalSources, color) == 3 &&
               offsetof(PectinMetalSources, transform) == 4, "Metal vertex sources");
#ifdef PECTIN_METAL_VERTEX_COMPARISON
_Static_assert(sizeof(PectinMetalVertex) == 52 && _Alignof(PectinMetalVertex) == 4 &&
               offsetof(PectinMetalVertex, position) == 0 && offsetof(PectinMetalVertex, texture0) == 16 &&
               offsetof(PectinMetalVertex, texture1) == 24 && offsetof(PectinMetalVertex, color) == 32 &&
               offsetof(PectinMetalVertex, valid) == 48, "Metal vertex fields");
#endif
_Static_assert(sizeof(PectinMetalArrayElement) == 16 && _Alignof(PectinMetalArrayElement) == 8 &&
               offsetof(PectinMetalArrayElement, element) == 0 && offsetof(PectinMetalArrayElement, index) == 8,
               "Metal reflected array element");
_Static_assert(sizeof(PectinMetalRecord) == 16 && _Alignof(PectinMetalRecord) == 8 &&
               offsetof(PectinMetalRecord, offset) == 0 && offsetof(PectinMetalRecord, valid) == 8 &&
               sizeof(PectinMetalInlineCopy) == 1, "Metal encoder record");
_Static_assert(sizeof(PectinMetalPointer) == 16 && _Alignof(PectinMetalPointer) == 8 &&
               offsetof(PectinMetalPointer, max_count) == 0 && offsetof(PectinMetalPointer, width) == 8 &&
               offsetof(PectinMetalPointer, count_index) == 9 && offsetof(PectinMetalPointer, range) == 10 &&
               offsetof(PectinMetalPointer, objects) == 11, "Metal recorded pointer");

PectinMetalPointer pectin_metal_recorded_pointer(const char *selector, size_t index, size_t arguments);
size_t pectin_metal_argument_offset(size_t base, size_t element, size_t stride, bool reflected);
PectinMetalArrayElement pectin_metal_array_element(size_t index, size_t ids, size_t length);
PectinMetalRecord pectin_metal_record(size_t length, size_t base, size_t index, size_t stride, size_t bytes);
uint64_t pectin_metal_texture_id(uint32_t issued);
size_t pectin_metal_texture_count(size_t first, size_t count, size_t limit);
struct PectinGeometry pectin_metal_geometry(uint8_t kind, bool packed);
#ifdef PECTIN_METAL_VERTEX_COMPARISON
// Borrow the initialized fields of a complete vertex only for this read.
PectinMetalVertex pectin_metal_vertex(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
float pectin_metal_point_size(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
#endif
PectinMetalSources pectin_metal_vertex_sources(int32_t shader, const uint8_t formats[8], const uint8_t buffers[8]);
PectinMetalInlineCopy pectin_metal_inline_copy(size_t length, size_t capacity, size_t local);
