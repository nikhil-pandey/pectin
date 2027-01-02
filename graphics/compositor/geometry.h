/* Layout checks for the compositor's read tracking and tile coverage.
 * Included after the native batch and blur_region definitions. */
#ifndef PECTIN_GEOMETRY_H
#define PECTIN_GEOMETRY_H
#include <stddef.h>
#include <stdbool.h>
#include "mfws.h"

struct pectin_coverage {
   int touched, full;
};

_Static_assert(sizeof(struct mfws_vertex) == 40 && _Alignof(struct mfws_vertex) == 4 &&
               offsetof(struct mfws_vertex, x) == 0 && offsetof(struct mfws_vertex, y) == 4 &&
               offsetof(struct mfws_vertex, u0) == 8 && offsetof(struct mfws_vertex, v0) == 12, "vertex coordinates");
_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12, "coverage bounds");
_Static_assert(sizeof(struct pectin_coverage) == 8 && _Alignof(struct pectin_coverage) == 4 &&
               offsetof(struct pectin_coverage, touched) == 0 && offsetof(struct pectin_coverage, full) == 4,
               "coverage counts");

struct pectin_blur_source {
   int taps, symmetry;
   uint32_t dst_width, dst_height, handle, width, height, pitch, offset;
   int format;
   bool clean, normalized, linear;
};
_Static_assert(sizeof(struct pectin_blur_source) == 44 && _Alignof(struct pectin_blur_source) == 4 &&
               offsetof(struct pectin_blur_source, taps) == 0 && offsetof(struct pectin_blur_source, symmetry) == 4 &&
               offsetof(struct pectin_blur_source, dst_width) == 8 && offsetof(struct pectin_blur_source, dst_height) == 12 &&
               offsetof(struct pectin_blur_source, handle) == 16 && offsetof(struct pectin_blur_source, width) == 20 &&
               offsetof(struct pectin_blur_source, height) == 24 && offsetof(struct pectin_blur_source, pitch) == 28 &&
               offsetof(struct pectin_blur_source, offset) == 32 && offsetof(struct pectin_blur_source, format) == 36 &&
               offsetof(struct pectin_blur_source, clean) == 40 && offsetof(struct pectin_blur_source, normalized) == 41 &&
               offsetof(struct pectin_blur_source, linear) == 42, "blur source");
_Static_assert(sizeof(struct blur_region) == 20 && _Alignof(struct blur_region) == 4 &&
               offsetof(struct blur_region, x) == 0 && offsetof(struct blur_region, y) == 4 &&
               offsetof(struct blur_region, w) == 8 && offsetof(struct blur_region, h) == 12 &&
               offsetof(struct blur_region, size) == 16, "blur crop");

#endif
