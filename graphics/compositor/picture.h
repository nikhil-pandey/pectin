/* Private records used for identical-picture detection under g_lock. */
#ifndef PECTIN_PICTURE_H
#define PECTIN_PICTURE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct drawn { uint32_t handle; uint64_t hash, gen; };
_Static_assert(sizeof(struct drawn) == 24 && _Alignof(struct drawn) == 8 &&
               offsetof(struct drawn, handle) == 0 && offsetof(struct drawn, hash) == 8 &&
               offsetof(struct drawn, gen) == 16, "drawn");

uint64_t pectin_picture_start(uint32_t surface_id, uint32_t width, uint32_t height);
bool pectin_picture_eligible(uint64_t hash, bool clear, uint32_t parts, bool failed, uint64_t before, uint64_t after);
bool pectin_picture_source(bool big, bool staged, bool second_plane, bool clean_generation);
bool pectin_picture_record(struct drawn history[256], uint32_t handle, uint64_t hash, uint64_t before, uint64_t after);
#endif
