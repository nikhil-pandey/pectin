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

struct pectin_color { float rgba[4]; };
struct pectin_clear { struct pectin_color color; uint32_t action; };
struct pectin_quad { struct mfws_vertex vertices[6]; };
_Static_assert(sizeof(struct pectin_color) == 16 && _Alignof(struct pectin_color) == 4 &&
               offsetof(struct pectin_color, rgba) == 0, "clear color");
_Static_assert(sizeof(struct pectin_clear) == 20 && _Alignof(struct pectin_clear) == 4 &&
               offsetof(struct pectin_clear, color) == 0 && offsetof(struct pectin_clear, action) == 16, "clear");
_Static_assert(sizeof(struct pectin_quad) == 240 && _Alignof(struct pectin_quad) == 4 &&
               offsetof(struct pectin_quad, vertices) == 0 && sizeof(struct mfws_vertex) == 40 &&
               offsetof(struct mfws_vertex, x) == 0 && offsetof(struct mfws_vertex, y) == 4 &&
               offsetof(struct mfws_vertex, r) == 24 && offsetof(struct mfws_vertex, g) == 28 &&
               offsetof(struct mfws_vertex, b) == 32 && offsetof(struct mfws_vertex, a) == 36, "full quad");

#endif
