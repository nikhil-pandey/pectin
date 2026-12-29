/* Only pass fields active for the selected surface. No client pointers
 * or uninitialized padding are interpreted by Rust. */
#ifndef PECTIN_VALIDATION_H
#define PECTIN_VALIDATION_H
#include "stage.h"
#include <stddef.h>

struct pectin_surface {
   uint32_t handle, va, offset, width, height, pitch, len, bpp;
   int fmt;
   uint32_t cpu, alpha_cpu, alpha_offset, alpha_pitch, chroma_width, chroma_height;
   uint32_t mip, normalized, linear, next_width, next_height, next_pitch, next_offset;
};

_Static_assert(sizeof(struct pectin_surface) == 88 && _Alignof(struct pectin_surface) == 4, "surface layout");
_Static_assert(offsetof(struct pectin_surface, handle) == 0, "surface.handle");
_Static_assert(offsetof(struct pectin_surface, va) == 4, "surface.va");
_Static_assert(offsetof(struct pectin_surface, offset) == 8, "surface.offset");
_Static_assert(offsetof(struct pectin_surface, width) == 12, "surface.width");
_Static_assert(offsetof(struct pectin_surface, height) == 16, "surface.height");
_Static_assert(offsetof(struct pectin_surface, pitch) == 20, "surface.pitch");
_Static_assert(offsetof(struct pectin_surface, len) == 24, "surface.len");
_Static_assert(offsetof(struct pectin_surface, bpp) == 28, "surface.bpp");
_Static_assert(offsetof(struct pectin_surface, fmt) == 32, "surface.fmt");
_Static_assert(offsetof(struct pectin_surface, cpu) == 36, "surface.cpu");
_Static_assert(offsetof(struct pectin_surface, alpha_cpu) == 40, "surface.alpha_cpu");
_Static_assert(offsetof(struct pectin_surface, alpha_offset) == 44, "surface.alpha_offset");
_Static_assert(offsetof(struct pectin_surface, alpha_pitch) == 48, "surface.alpha_pitch");
_Static_assert(offsetof(struct pectin_surface, chroma_width) == 52, "surface.chroma_width");
_Static_assert(offsetof(struct pectin_surface, chroma_height) == 56, "surface.chroma_height");
_Static_assert(offsetof(struct pectin_surface, mip) == 60, "surface.mip");
_Static_assert(offsetof(struct pectin_surface, normalized) == 64, "surface.normalized");
_Static_assert(offsetof(struct pectin_surface, linear) == 68, "surface.linear");
_Static_assert(offsetof(struct pectin_surface, next_width) == 72, "surface.next_width");
_Static_assert(offsetof(struct pectin_surface, next_height) == 76, "surface.next_height");
_Static_assert(offsetof(struct pectin_surface, next_pitch) == 80, "surface.next_pitch");
_Static_assert(offsetof(struct pectin_surface, next_offset) == 84, "surface.next_offset");

struct pectin_destination {
   struct pectin_surface surface;
   int op, blend, edge, taps, formats[2];
};
_Static_assert(sizeof(struct pectin_destination) == 112 && _Alignof(struct pectin_destination) == 4,
               "destination");
#define CHECK_DST(field, offset) _Static_assert(offsetof(struct pectin_destination, field) == offset, #field)
CHECK_DST(surface, 0);
CHECK_DST(op, 88);
CHECK_DST(blend, 92);
CHECK_DST(edge, 96);
CHECK_DST(taps, 100);
CHECK_DST(formats, 104);
#undef CHECK_DST

const char *pectin_validate_texture(struct pectin_surface src, int op, int index, uint32_t target);

static inline struct pectin_surface
surface_fields(const struct mfws_surface *s, int fmt, bool texture)
{
   struct pectin_surface value = {
      .handle = s->handle, .va = s->handle ? s->va : 0, .offset = s->handle ? s->bo_offset : 0,
      .width = s->width, .height = s->height, .pitch = s->pitch, .len = s->len,
      .bpp = texture ? 0 : s->bpp, .fmt = fmt,
   };
   if (fmt == MFWS_FMT_XR10_2P || (texture && mfws_fmt_ycc_planes(fmt))) {
      value.alpha_pitch = s->alpha_pitch;
      if (s->handle)
         value.alpha_offset = s->alpha_off;
      else if (texture)
         value.alpha_cpu = s->alpha_cpu != NULL;
      if (mfws_fmt_ycc_planes(fmt)) {
         value.chroma_width = s->c_width;
         value.chroma_height = s->c_height;
      }
   }
   if (texture) {
      value.cpu = !s->handle && s->cpu;
      value.mip = s->next_mix > 0.0f;
      if (s->handle && value.mip) {
         value.normalized = !!s->normalized;
         value.linear = !!s->linear;
         value.next_width = s->next_width;
         value.next_height = s->next_height;
         value.next_pitch = s->next_pitch;
         value.next_offset = s->next_offset;
      }
   }
   return value;
}

static inline struct pectin_destination
destination_fields(const struct mfws_draw *d, const struct stage_draw *n)
{
   const bool edge = n->op == MFWS_OP_COPY_CLAMP || n->op == MFWS_OP_CS_CAP_DS ||
                     n->op == MFWS_OP_HDR_BACKDROP_QUARTER;
   return (struct pectin_destination){
      surface_fields(&d->dst, d->dst.fmt, false), n->op, d->blend, edge ? d->copy_edge : 0,
      n->op == MFWS_OP_CS_BLUR ? d->blur_taps : 0, {n->fmt[0], n->fmt[1]},
   };
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
const char *pectin_validate_target(struct pectin_destination);

static inline const char *
validate_target(const struct mfws_draw *d, const struct stage_draw *n)
{
   return pectin_validate_target(destination_fields(d, n));
}
#endif

static inline const char *
validate_texture(const struct mfws_draw *d, const struct stage_draw *n, int t)
{
   return pectin_validate_texture(surface_fields(&d->tex[t], n->fmt[t], true), n->op, t, d->dst.handle);
}

struct pectin_color { float rgba[4]; };
struct pectin_clear { struct pectin_color color; uint32_t action; };
struct pectin_quad { struct mfws_vertex vertices[6]; };
enum { PECTIN_CLEAR_REJECT, PECTIN_CLEAR_DRAW, PECTIN_CLEAR_HW };
_Static_assert(sizeof(struct pectin_color) == 16 && _Alignof(struct pectin_color) == 4 &&
               offsetof(struct pectin_color, rgba) == 0, "clear color");
_Static_assert(sizeof(struct pectin_clear) == 20 && _Alignof(struct pectin_clear) == 4 &&
               offsetof(struct pectin_clear, color) == 0 && offsetof(struct pectin_clear, action) == 16, "clear");
_Static_assert(sizeof(struct pectin_quad) == 240 && _Alignof(struct pectin_quad) == 4 &&
               offsetof(struct pectin_quad, vertices) == 0 && sizeof(struct mfws_vertex) == 40 &&
               offsetof(struct mfws_vertex, x) == 0 && offsetof(struct mfws_vertex, y) == 4 &&
               offsetof(struct mfws_vertex, r) == 24 && offsetof(struct mfws_vertex, g) == 28 &&
               offsetof(struct mfws_vertex, b) == 32 && offsetof(struct mfws_vertex, a) == 36, "full quad");

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_clear pectin_plan_clear(struct pectin_surface dst, struct pectin_color input);
struct pectin_quad pectin_full_quad(uint32_t width, uint32_t height, struct pectin_color color, bool copy);
bool pectin_display_pair(struct pectin_surface src, struct pectin_surface display);
bool pectin_tile_copy(struct pectin_surface src, struct pectin_surface display, int count);
#endif

static inline struct pectin_surface
display_fields(const struct mfws_surface *s)
{
   return (struct pectin_surface){.handle = s->handle, .width = s->width, .height = s->height, .fmt = s->fmt};
}

static inline struct pectin_surface
display_storage(const struct mfws_surface *s)
{
   struct pectin_surface result = display_fields(s);
   if (s->handle) {
      result.offset = s->bo_offset;
      result.pitch = s->pitch;
      result.len = s->len;
      result.bpp = s->bpp;
   }
   return result;
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
static inline struct pectin_surface
clear_fields(const struct mfws_surface *s)
{
   struct pectin_surface dst = display_storage(s);
   if (s->handle)
      dst.va = s->va;
   return dst;
}

static inline struct pectin_clear
plan_clear(const struct mfws_surface *s, const float rgba[4])
{
   return pectin_plan_clear(clear_fields(s), (struct pectin_color){{rgba[0], rgba[1], rgba[2], rgba[3]}});
}
#endif
#endif
