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

typedef enum : uint8_t {
    PectinInlineEmpty, PectinInlineLocal, PectinInlineReuse, PectinInlineGrow,
} PectinMetalInlineCopy;

// Defined and checked beside the encoder's geometry helpers.
struct PectinGeometry;

_Static_assert(sizeof(PectinMetalArrayElement) == 16 && _Alignof(PectinMetalArrayElement) == 8 &&
               offsetof(PectinMetalArrayElement, element) == 0 && offsetof(PectinMetalArrayElement, index) == 8,
               "Metal reflected array element");
_Static_assert(sizeof(PectinMetalRecord) == 16 && _Alignof(PectinMetalRecord) == 8 &&
               offsetof(PectinMetalRecord, offset) == 0 && offsetof(PectinMetalRecord, valid) == 8 &&
               sizeof(PectinMetalInlineCopy) == 1, "Metal encoder record");

size_t pectin_metal_argument_offset(size_t base, size_t element, size_t stride, bool reflected);
PectinMetalArrayElement pectin_metal_array_element(size_t index, size_t ids, size_t length);
PectinMetalRecord pectin_metal_record(size_t length, size_t base, size_t index, size_t stride, size_t bytes);
uint64_t pectin_metal_texture_id(uint32_t issued);
size_t pectin_metal_texture_count(size_t first, size_t count, size_t limit);
struct PectinGeometry pectin_metal_geometry(uint8_t kind, bool packed);
PectinMetalInlineCopy pectin_metal_inline_copy(size_t length, size_t capacity, size_t local);
