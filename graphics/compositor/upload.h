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

unsigned pectin_fmt_bpp(int fmt);
uint32_t pectin_second_rows(struct pectin_image image);
uint32_t pectin_second_bytes(struct pectin_image image);
uint64_t pectin_upload_size(struct pectin_image image, uint32_t *pitch, uint32_t *offset, uint32_t *second_pitch);
void pectin_copy_planes(struct pectin_image image, uint8_t *dst, uint32_t pitch, uint32_t offset, uint32_t second_pitch,
                        const void *src, uint32_t src_pitch, const void *second, uint32_t second_src_pitch);
bool pectin_same_rows(const uint8_t *packed, uint32_t stride, const uint8_t *source, uint32_t pitch,
                      uint32_t bytes, uint32_t height);

static inline struct pectin_image
upload_image(const struct mfws_surface *s, int fmt)
{
   return (struct pectin_image){s->width, s->height, mfws_fmt_ycc_planes(fmt) ? s->c_width : 0,
                               mfws_fmt_ycc_planes(fmt) ? s->c_height : 0, fmt};
}

static inline uint32_t
plane1_rows(const struct mfws_surface *s, int fmt)
{
   return pectin_second_rows(upload_image(s, fmt));
}

static inline uint32_t
plane1_row_bytes(const struct mfws_surface *s, int fmt)
{
   return pectin_second_bytes(upload_image(s, fmt));
}

static inline uint64_t
upload_bytes_need(const struct mfws_surface *s, int fmt, uint32_t *pitch, uint32_t *offset, uint32_t *second_pitch)
{
   return pectin_upload_size(upload_image(s, fmt), pitch, offset, second_pitch);
}

static inline void
copy_surface_planes(uint8_t *dst, const struct mfws_surface *s, int fmt, uint32_t pitch, uint32_t offset,
                    uint32_t second_pitch)
{
   bool second = mfws_fmt_has_plane1(fmt);
   pectin_copy_planes(upload_image(s, fmt), dst, pitch, offset, second_pitch, s->cpu, s->pitch,
                      second ? s->alpha_cpu : 0, second && s->alpha_cpu ? s->alpha_pitch : 0);
}
#endif
