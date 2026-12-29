/* Job-pool operations under g_lock. Callbacks run synchronously, keep the
 * lock held, never unwind and do not modify the scanout pairing table.
 * Native slot and BO storage remains live through GPU completion. */
#ifndef PECTIN_POOL_H
#define PECTIN_POOL_H
#include "order.h"

struct pectin_pool_source {
   uint64_t generation;
   uint32_t surface;
   bool same_clear;
};
struct pectin_pool {
   const struct pectin_order *order;
   const struct pectin_displays *displays;
   struct pectin_target_key (*target)(const struct mfws_surface *);
   struct pectin_pool_source (*source)(const struct mfws_surface *);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*wait)(int slot);
   bool (*create)(const struct mfws_surface *, struct pectin_raster_storage,
                  const struct pectin_scanout *twin, const float *clear);
   void (*configure)(bool paired, bool bbox, bool tile_cover);
   void (*destroy)(const char *fault);
   bool (*attach)(struct mf_job *part, uint32_t *draws);
#else
   const struct mfws_surface *held;
   struct pectin_client (*storage)(const struct mfws_surface *);
   /* Preserve the full client record and lend the retired slot's pool.
    * Jobs retain the addresses of the two inline wrappers until retirement. */
   struct mf_job_pool *(*save)(const struct mfws_surface *);
   struct mf_bo *dst, *twin;
   uint32_t *foreign_count;
   char *blur;
#endif
};

/* A null clear loads existing contents. Otherwise provide four initialized
 * floats, including when the held clear itself is replayed. Creation copies
 * the surface and clear immediately. Attach reports draws only on success.
 * The AIR pass and receipt have the lifetime and alignment from mfws.h. */
#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_begin_pooled(const struct pectin_pool *, const struct mfws_surface *, const float *clear);
#endif
bool pectin_join_part(const struct pectin_pool *, bool initialized, const struct mfws_surface *,
                      struct mf_job *, uint64_t *receipt);
void pectin_submit_others(const struct pectin_pool *, const struct mfws_surface *);
bool pectin_end_encoding(const struct pectin_order *);

_Static_assert(sizeof(struct pectin_pool_source) == 16 && _Alignof(struct pectin_pool_source) == 8 &&
               offsetof(struct pectin_pool_source, generation) == 0 && offsetof(struct pectin_pool_source, surface) == 8 &&
               offsetof(struct pectin_pool_source, same_clear) == 12, "pool source");
_Static_assert(_Alignof(struct pectin_pool) == 8, "pool operations");
#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_pool, field) == offset, "pool " #field)
CHECK_OP(order, 0);
CHECK_OP(displays, 8);
CHECK_OP(target, 16);
CHECK_OP(source, 24);
#ifdef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct pectin_pool) == 72, "scripted pool operations");
CHECK_OP(wait, 32);
CHECK_OP(create, 40);
CHECK_OP(configure, 48);
CHECK_OP(destroy, 56);
CHECK_OP(attach, 64);
#else
_Static_assert(sizeof(struct pectin_pool) == 88 && MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2, "pool operations");
CHECK_OP(held, 32);
CHECK_OP(storage, 40);
CHECK_OP(save, 48);
CHECK_OP(dst, 56);
CHECK_OP(twin, 64);
CHECK_OP(foreign_count, 72);
CHECK_OP(blur, 80);
#endif
#undef CHECK_OP
#endif
