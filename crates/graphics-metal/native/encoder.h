#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t offset;
    bool valid;
} PectinMetalRecord;

// The encoder owns both fields, initially null and zero. The large copy
// remains allocated across draws. Only the encoder frees its last value.
typedef struct {
    uint8_t **bytes;
    size_t *capacity;
} PectinMetalStorage;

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
               offsetof(PectinMetalRecord, offset) == 0 && offsetof(PectinMetalRecord, valid) == 8, "Metal encoder record");
_Static_assert(sizeof(PectinMetalStorage) == 16 && _Alignof(PectinMetalStorage) == 8 &&
               offsetof(PectinMetalStorage, bytes) == 0 && offsetof(PectinMetalStorage, capacity) == 8,
               "Metal inline allocation");

size_t pectin_metal_argument_offset(size_t base, size_t element, size_t stride, bool reflected);
#if defined(PECTIN_METAL_ARGUMENT_COMPARISON) || defined(PECTIN_METAL_VERTEX_COMPARISON)
PectinMetalRecord pectin_metal_record(size_t length, size_t base, size_t index, size_t stride, size_t bytes);
#endif
uint64_t pectin_metal_texture_id(uint32_t issued);
size_t pectin_metal_texture_count(size_t first, size_t count, size_t limit);
#ifdef PECTIN_METAL_VERTEX_COMPARISON
struct PectinGeometry pectin_metal_geometry(uint8_t kind, bool packed);
// Borrow the initialized fields of a complete vertex only for this read.
PectinMetalVertex pectin_metal_vertex(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
float pectin_metal_point_size(struct PectinGeometry layout, const uint8_t *base, size_t bytes, size_t index);
#endif
// The source must be disjoint from the encoder's private slots. The
// optional compute slot and length are supplied together for slots 0..11.
void pectin_metal_inline_copy(PectinMetalStorage, size_t *active, uint8_t local[512], const void *bytes, size_t length);
bool pectin_metal_compute_bytes(PectinMetalStorage, size_t *active, uint8_t local[256], size_t *local_length,
                                const void *bytes, size_t length, bool window_server);
struct mfcs_buffer;
// Supply storage at setBytes time. A null storage binds an existing copy.
struct mfcs_buffer pectin_metal_inline_buffer(const void *bytes, size_t length, PectinMetalStorage *storage);

#ifdef __OBJC__
// The encoder retains the reflected tree. All property readers are synchronous
// and return borrowed objects or copied values. A nil root selects fixed slots.
typedef struct {
    id list;
    size_t count;
} PectinMetalMembers;

typedef struct {
    id object;
    size_t index;
} PectinMetalMember;

// A selected member supplies its byte offset. An accepted array element
// supplies its byte stride. Width-only queries do not read either value.
typedef struct {
    size_t bytes;
    id structure, array;
} PectinMetalField;

typedef struct {
    PectinMetalMembers (*members)(id);
    PectinMetalMember (*member)(id, size_t);
    PectinMetalField (*field)(id);
    id (*structure)(id);
    id (*array)(id);
    id (*element_structure)(id);
    id (*element_array)(id);
    size_t (*length)(id);
    PectinMetalField (*element)(id);
} PectinMetalReflection;

_Static_assert(sizeof(PectinMetalMembers) == 16 && _Alignof(PectinMetalMembers) == 8 &&
               offsetof(PectinMetalMembers, list) == 0 && offsetof(PectinMetalMembers, count) == 8,
               "Metal reflected member list");
_Static_assert(sizeof(PectinMetalMember) == 16 && _Alignof(PectinMetalMember) == 8 &&
               offsetof(PectinMetalMember, object) == 0 && offsetof(PectinMetalMember, index) == 8,
               "Metal reflected member");
_Static_assert(sizeof(PectinMetalField) == 24 && _Alignof(PectinMetalField) == 8 &&
               offsetof(PectinMetalField, bytes) == 0 && offsetof(PectinMetalField, structure) == 8 &&
               offsetof(PectinMetalField, array) == 16, "Metal reflected field");
_Static_assert(sizeof(PectinMetalReflection) == 72 && _Alignof(PectinMetalReflection) == 8 &&
               offsetof(PectinMetalReflection, members) == 0 && offsetof(PectinMetalReflection, member) == 8 &&
               offsetof(PectinMetalReflection, field) == 16 && offsetof(PectinMetalReflection, structure) == 24 &&
               offsetof(PectinMetalReflection, array) == 32 && offsetof(PectinMetalReflection, element_structure) == 40 &&
               offsetof(PectinMetalReflection, element_array) == 48 && offsetof(PectinMetalReflection, length) == 56 &&
               offsetof(PectinMetalReflection, element) == 64, "Metal argument reflection");

PectinMetalRecord pectin_metal_argument_field(const PectinMetalReflection *, id root, size_t length, size_t base,
                                              size_t index, size_t size);
#endif
