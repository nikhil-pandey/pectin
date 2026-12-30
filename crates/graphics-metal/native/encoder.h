#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t offset;
    bool valid;
} PectinMetalRecord;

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
_Static_assert(sizeof(PectinMetalRecord) == 16 && _Alignof(PectinMetalRecord) == 8 &&
               offsetof(PectinMetalRecord, offset) == 0 && offsetof(PectinMetalRecord, valid) == 8 &&
               sizeof(PectinMetalInlineCopy) == 1, "Metal encoder record");

size_t pectin_metal_argument_offset(size_t base, size_t element, size_t stride, bool reflected);
PectinMetalRecord pectin_metal_record(size_t length, size_t base, size_t index, size_t stride, size_t bytes);
uint64_t pectin_metal_texture_id(uint32_t issued);
size_t pectin_metal_texture_count(size_t first, size_t count, size_t limit);
#ifdef PECTIN_METAL_VERTEX_COMPARISON
struct PectinGeometry pectin_metal_geometry(uint8_t kind, bool packed);
// Borrow the initialized fields of a complete vertex only for this read.
PectinMetalVertex pectin_metal_vertex(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
float pectin_metal_point_size(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
#endif
PectinMetalInlineCopy pectin_metal_inline_copy(size_t length, size_t capacity, size_t local);

#ifdef __OBJC__
// The encoder retains the reflected tree. All property readers are synchronous
// and return borrowed objects or copied values. A nil root selects fixed slots.
typedef struct {
    id (*members)(id);
    size_t (*count)(id);
    id (*member)(id, size_t);
    size_t (*index)(id);
    size_t (*offset)(id);
    id (*structure)(id);
    id (*array)(id);
    id (*element_structure)(id);
    id (*element_array)(id);
    size_t (*length)(id);
    size_t (*stride)(id);
} PectinMetalReflection;

_Static_assert(sizeof(PectinMetalReflection) == 88 && _Alignof(PectinMetalReflection) == 8 &&
               offsetof(PectinMetalReflection, members) == 0 && offsetof(PectinMetalReflection, count) == 8 &&
               offsetof(PectinMetalReflection, member) == 16 && offsetof(PectinMetalReflection, index) == 24 &&
               offsetof(PectinMetalReflection, offset) == 32 && offsetof(PectinMetalReflection, structure) == 40 &&
               offsetof(PectinMetalReflection, array) == 48 && offsetof(PectinMetalReflection, element_structure) == 56 &&
               offsetof(PectinMetalReflection, element_array) == 64 && offsetof(PectinMetalReflection, length) == 72 &&
               offsetof(PectinMetalReflection, stride) == 80, "Metal argument reflection");

PectinMetalRecord pectin_metal_argument_field(const PectinMetalReflection *, id root, size_t length, size_t base,
                                              size_t index, size_t size);
#endif
