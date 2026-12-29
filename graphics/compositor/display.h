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
enum { PECTIN_PRESENT_REJECT, PECTIN_PRESENT_COPY, PECTIN_PRESENT_CONVERT, PECTIN_PRESENT_STANDALONE };
struct pectin_conversion { uint64_t key; struct pectin_selected streams; };

#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_same_target(struct pectin_target_key, struct pectin_target_key);
/* Read the full layouts only after accepting the active display fields.
 * The projection runs synchronously under g_lock and cannot access the table. */
void pectin_attach_scanout(struct pectin_displays *, struct pectin_surface source, struct pectin_surface display,
                           const struct mfws_surface *src, const struct mfws_surface *bgra,
                           struct pectin_pair (*layout)(const struct mfws_surface *, const struct mfws_surface *));
void pectin_pair_scanout(struct pectin_displays *, struct pectin_target_key, struct pectin_scanout);
const struct pectin_scanout *pectin_find_scanout(const struct pectin_displays *, struct pectin_target_key);
void pectin_forget_scanout(struct pectin_displays *, uint32_t handle);
bool pectin_display_in_use(struct pectin_output, uint32_t handle);
uint32_t pectin_presentation(struct pectin_output, struct pectin_target_key open, struct pectin_target_key source,
                             uint32_t handle, int count);
struct pectin_conversion pectin_conversion(const struct pectin_draw_room *, struct mf_bo *const *bos);
void pectin_record_display(struct pectin_draw_progress *, uint32_t mode);

/* Render targets from rv_gpu_describe have initialized layout fields,
 * including zero alpha offset and pitch for a single plane. The original
 * same_surface compared both fields regardless of format. */
static inline struct pectin_target_key
target_key(const struct mfws_surface *s)
{
   return (struct pectin_target_key){s->handle, s->va, s->bo_offset, s->width, s->height,
                                 s->pitch, s->fmt, s->alpha_off, s->alpha_pitch};
}

static inline bool
same_surface(const struct mfws_surface *a, const struct mfws_surface *b)
{
   return pectin_same_target(target_key(a), target_key(b));
}

static inline struct pectin_scanout
scanout_storage(const struct mfws_surface *s)
{
   return (struct pectin_scanout){target_storage(s), s->bo_offset, s->width, s->height, s->pitch};
}

static inline struct pectin_pair
pair_layout(const struct mfws_surface *src, const struct mfws_surface *bgra)
{
   return (struct pectin_pair){target_key(src), scanout_storage(bgra)};
}
#else
/* Rust validates the display fields before reading either complete layout. */
void pectin_attach_scanout(struct pectin_displays *, const struct mfws_surface *src,
                           const struct mfws_surface *bgra);
#endif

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
CHECK_LAYOUT(pectin_conversion, 32, 8);
CHECK_FIELD(pectin_conversion, key, 0);
CHECK_FIELD(pectin_conversion, streams, 8);
_Static_assert(sizeof(struct mf_rect) == sizeof(int[4]) && offsetof(struct mf_rect, x0) == 0 &&
               offsetof(struct mf_rect, y0) == sizeof(int) && offsetof(struct mf_rect, x1) == 2 * sizeof(int) &&
               offsetof(struct mf_rect, y1) == 3 * sizeof(int), "scanout damage rectangles");
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
