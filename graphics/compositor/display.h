/* Display-pair lifetime and scanout operations. Caller holds g_lock. */
#ifndef PECTIN_DISPLAY_H
#define PECTIN_DISPLAY_H
#include "draw_plan.h"

struct pectin_target_key {
   uint32_t handle, va, offset, width, height, pitch;
   int format;
   uint32_t alpha_offset, alpha_pitch;
};
struct pectin_scanout {
   struct pectin_client client;
   uint32_t offset, width, height, pitch;
};
struct pectin_pair { struct pectin_target_key source; struct pectin_scanout scanout; };
struct pectin_displays { struct pectin_pair pairs[12]; uint32_t next; };
struct pectin_output { uint32_t handle, draws; bool second, stored, copy; };

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_target_key, 36, 4);
CHECK_FIELD(pectin_target_key, handle, 0);
CHECK_FIELD(pectin_target_key, va, 4);
CHECK_FIELD(pectin_target_key, offset, 8);
CHECK_FIELD(pectin_target_key, width, 12);
CHECK_FIELD(pectin_target_key, height, 16);
CHECK_FIELD(pectin_target_key, pitch, 20);
CHECK_FIELD(pectin_target_key, format, 24);
CHECK_FIELD(pectin_target_key, alpha_offset, 28);
CHECK_FIELD(pectin_target_key, alpha_pitch, 32);
CHECK_LAYOUT(pectin_scanout, 48, 8);
CHECK_FIELD(pectin_scanout, client, 0);
CHECK_FIELD(pectin_scanout, offset, 32);
CHECK_FIELD(pectin_scanout, width, 36);
CHECK_FIELD(pectin_scanout, height, 40);
CHECK_FIELD(pectin_scanout, pitch, 44);
CHECK_LAYOUT(pectin_pair, 88, 8);
CHECK_FIELD(pectin_pair, source, 0);
CHECK_FIELD(pectin_pair, scanout, 40);
CHECK_LAYOUT(pectin_displays, 1064, 8);
CHECK_FIELD(pectin_displays, pairs, 0);
CHECK_FIELD(pectin_displays, next, 1056);
CHECK_LAYOUT(pectin_output, 12, 4);
CHECK_FIELD(pectin_output, handle, 0);
CHECK_FIELD(pectin_output, draws, 4);
CHECK_FIELD(pectin_output, second, 8);
CHECK_FIELD(pectin_output, stored, 9);
CHECK_FIELD(pectin_output, copy, 10);
_Static_assert(sizeof(struct mf_rect) == sizeof(int[4]) && offsetof(struct mf_rect, x0) == 0 &&
               offsetof(struct mf_rect, y0) == sizeof(int) && offsetof(struct mf_rect, x1) == 2 * sizeof(int) &&
               offsetof(struct mf_rect, y1) == 3 * sizeof(int), "scanout damage rectangles");
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
