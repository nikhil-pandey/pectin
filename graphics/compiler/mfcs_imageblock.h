/* Mesa operations for compute imageblock flushes. Include after ib_step
 * from mfcs_hoist.h and texture builders in mfcs.c. */
#ifndef PECTIN_MFCS_IMAGEBLOCK_H
#define PECTIN_MFCS_IMAGEBLOCK_H

#include "air_imageblock.h"

/* Keep the 16-bit intermediate inside Mesa. All definitions returned through
 * the texture builder interface have 32-bit components. */
static nir_def *
ib_load(nir_builder *b, nir_def *offset, uint32_t count, uint32_t bits, uint32_t align, bool is_float)
{
   nir_def *v = nir_load_shared(b, count, bits, offset, .align_mul = align, .align_offset = 0);
   if (!v || bits == 32)
      return v;
   return is_float ? nir_f2f32(b, v) : nir_u2u32(b, v);
}

static nir_def *
ib_begin_loop(nir_builder *b, nir_def *start, nir_def *total, nir_variable **counter)
{
   *counter = nir_local_variable_create(b->impl, glsl_uint_type(), "ib_i");
   if (!*counter)
      return NULL;
   nir_store_var(b, *counter, start, 1);
   nir_push_loop(b);
   nir_def *i = nir_load_var(b, *counter);
   if (!i)
      return NULL;
   nir_def *done = nir_uge(b, i, total);
   if (!done)
      return NULL;
   nir_push_if(b, done);
   nir_jump(b, nir_jump_break);
   nir_pop_if(b, NULL);
   return i;
}

static void
ib_end_loop(nir_builder *b, nir_variable *counter, nir_def *next)
{
   nir_store_var(b, counter, next, 1);
   nir_pop_loop(b, NULL);
}

struct pectin_ib_ops {
   const uint32_t (*formats)[2][2][4];
   struct ib_step (*step)(nir_def *, uint32_t);
   nir_def *(*invocation)(nir_builder *);
   nir_def *(*udiv)(nir_builder *, nir_def *, nir_def *);
   nir_def *(*load)(nir_builder *, nir_def *, uint32_t, uint32_t, uint32_t, bool);
   nir_def *(*pad)(nir_builder *, nir_def *);
   nir_def *(*begin_loop)(nir_builder *, nir_def *, nir_def *, nir_variable **);
   void (*end_loop)(nir_builder *, nir_variable *, nir_def *);
};

static const struct pectin_ib_ops ib_ops = {
   .formats = &ib_slice_formats,
   .step = ib_step,
   .invocation = nir_load_local_invocation_index,
   .udiv = nir_udiv,
   .load = ib_load,
   .pad = nir_pad_vec4,
   .begin_loop = ib_begin_loop,
   .end_loop = ib_end_loop,
};

struct pectin_ib_flush {
   struct pectin_sample_builder builder;
   const struct pectin_ib_ops *ops;
   nir_def *dst_size, *member, *origin, *lod;
   uint32_t format, physical, width, base, pixel_bytes;
   bool coherent;
};

_Static_assert(sizeof(struct pectin_ib_ops) == 64 && _Alignof(struct pectin_ib_ops) == 8, "pectin_ib_ops");
_Static_assert(offsetof(struct pectin_ib_ops, formats) == 0, "formats");
_Static_assert(offsetof(struct pectin_ib_ops, step) == 8, "step");
_Static_assert(offsetof(struct pectin_ib_ops, invocation) == 16, "invocation");
_Static_assert(offsetof(struct pectin_ib_ops, udiv) == 24, "udiv");
_Static_assert(offsetof(struct pectin_ib_ops, load) == 32, "load");
_Static_assert(offsetof(struct pectin_ib_ops, pad) == 40, "pad");
_Static_assert(offsetof(struct pectin_ib_ops, begin_loop) == 48, "begin_loop");
_Static_assert(offsetof(struct pectin_ib_ops, end_loop) == 56, "end_loop");
_Static_assert(sizeof(struct pectin_ib_flush) == 128 && _Alignof(struct pectin_ib_flush) == 8, "pectin_ib_flush");
_Static_assert(offsetof(struct pectin_ib_flush, builder) == 0, "builder");
_Static_assert(offsetof(struct pectin_ib_flush, ops) == 64, "ops");
_Static_assert(offsetof(struct pectin_ib_flush, dst_size) == 72, "dst_size");
_Static_assert(offsetof(struct pectin_ib_flush, member) == 80, "member");
_Static_assert(offsetof(struct pectin_ib_flush, origin) == 88, "origin");
_Static_assert(offsetof(struct pectin_ib_flush, lod) == 96, "lod");
_Static_assert(offsetof(struct pectin_ib_flush, format) == 104, "format");
_Static_assert(offsetof(struct pectin_ib_flush, physical) == 108, "physical");
_Static_assert(offsetof(struct pectin_ib_flush, width) == 112, "width");
_Static_assert(offsetof(struct pectin_ib_flush, base) == 116, "base");
_Static_assert(offsetof(struct pectin_ib_flush, pixel_bytes) == 120, "pixel_bytes");
_Static_assert(offsetof(struct pectin_ib_flush, coherent) == 124, "coherent");

#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_imageblock_flush(const struct pectin_ib_flush *);
#endif

#endif
