/* Private projection of batch dependencies and texture sync state. */
#ifndef PECTIN_BATCH_H
#define PECTIN_BATCH_H

#include "mfws.h"
#include <stdbool.h>
#include <stddef.h>

struct pectin_batch {
   bool parked, active, draws, failed, second_store, copy, large_cache, large_upload;
};
struct pectin_content { uint32_t handle, va; uint64_t generation; };
struct pectin_history { struct pectin_content entries[64]; uint32_t next; };

bool pectin_same_memory(struct mfws_ref, struct mfws_ref);
bool pectin_can_park(struct pectin_batch state, uint64_t size, uint64_t pixels);
bool pectin_lets_pass(struct mfws_ref target, uint32_t twin, struct mfws_ref dst,
                      const struct mfws_ref *reads, uint32_t count, const void *job, const void *area,
                      bool (*batch_reads)(const void *, struct mfws_ref),
                      bool (*untouched)(const void *, const void *));
bool pectin_synced_at(const struct pectin_history *, struct pectin_content);
void pectin_synced_record(struct pectin_history *, struct pectin_content, bool no_sync, uint32_t dst);

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(mfws_ref, 8, 4);
CHECK_FIELD(mfws_ref, handle, 0);
CHECK_FIELD(mfws_ref, surface_id, 4);
CHECK_LAYOUT(pectin_batch, 8, 1);
CHECK_FIELD(pectin_batch, parked, 0);
CHECK_FIELD(pectin_batch, active, 1);
CHECK_FIELD(pectin_batch, draws, 2);
CHECK_FIELD(pectin_batch, failed, 3);
CHECK_FIELD(pectin_batch, second_store, 4);
CHECK_FIELD(pectin_batch, copy, 5);
CHECK_FIELD(pectin_batch, large_cache, 6);
CHECK_FIELD(pectin_batch, large_upload, 7);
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
