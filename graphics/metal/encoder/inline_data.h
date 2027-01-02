#pragma once
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "../../../crates/graphics-metal/native/encoder.h"

// The encoder owns the copy. Reuse a large allocation across draws while
// keeping small constants in the slot itself. Only length marks a live copy.
typedef struct {
    size_t length, capacity;
    uint8_t *large;
    uint8_t local[512];
} PectinInlineData;

static inline const uint8_t *pectin_inline_bytes(const PectinInlineData *slot) {
    if (!slot->length) return NULL;
    return slot->length <= sizeof(slot->local) ? slot->local : slot->large;
}

static inline void pectin_inline_copy(PectinInlineData *slot, const void *bytes, size_t length) {
    _Static_assert(sizeof(slot->local) == 512, "Metal inline storage");
    const PectinMetalStorage storage = {&slot->large, &slot->capacity};
    pectin_metal_inline_copy(storage, &slot->length, slot->local, bytes, length);
}
