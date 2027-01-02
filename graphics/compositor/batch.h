/* Native storage for the compositor's texture sync history. */
#ifndef PECTIN_BATCH_H
#define PECTIN_BATCH_H

#include "mfws.h"
#include <stdbool.h>
#include <stddef.h>

struct pectin_content { uint32_t handle, va; uint64_t generation; };
struct pectin_history { struct pectin_content entries[64]; uint32_t next; };

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_content, 16, 8);
CHECK_FIELD(pectin_content, handle, 0);
CHECK_FIELD(pectin_content, va, 4);
CHECK_FIELD(pectin_content, generation, 8);
CHECK_LAYOUT(pectin_history, 1032, 8);
CHECK_FIELD(pectin_history, entries, 0);
CHECK_FIELD(pectin_history, next, 1024);
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
