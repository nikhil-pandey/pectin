/* Private adapters for the Rust compositor. Only pass initialized surface fields. */
#ifndef PECTIN_UPLOAD_H
#define PECTIN_UPLOAD_H
#include "mfws.h"
#include <stdbool.h>
#include <stddef.h>

struct pectin_image {
   uint32_t width, height, c_width, c_height;
   int fmt;
};

_Static_assert(sizeof(struct pectin_image) == 20 && _Alignof(struct pectin_image) == 4, "pectin_image layout");
_Static_assert(offsetof(struct pectin_image, width) == 0, "pectin_image.width");
_Static_assert(offsetof(struct pectin_image, height) == 4, "pectin_image.height");
_Static_assert(offsetof(struct pectin_image, c_width) == 8, "pectin_image.c_width");
_Static_assert(offsetof(struct pectin_image, c_height) == 12, "pectin_image.c_height");
_Static_assert(offsetof(struct pectin_image, fmt) == 16, "pectin_image.fmt");

#ifdef PECTIN_COMPOSITOR_COMPARISON
unsigned pectin_fmt_bpp(int fmt);
#endif

static inline struct pectin_image
upload_image(const struct mfws_surface *s, int fmt)
{
   return (struct pectin_image){s->width, s->height, mfws_fmt_ycc_planes(fmt) ? s->c_width : 0,
                               mfws_fmt_ycc_planes(fmt) ? s->c_height : 0, fmt};
}
#endif
