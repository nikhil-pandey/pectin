/* Private records used for identical-picture detection under g_lock. */
#ifndef PECTIN_PICTURE_H
#define PECTIN_PICTURE_H
#include <stddef.h>
#include <stdint.h>

struct drawn { uint32_t handle; uint64_t hash, gen; };
_Static_assert(sizeof(struct drawn) == 24 && _Alignof(struct drawn) == 8 &&
               offsetof(struct drawn, handle) == 0 && offsetof(struct drawn, hash) == 8 &&
               offsetof(struct drawn, gen) == 16, "drawn");
#endif
