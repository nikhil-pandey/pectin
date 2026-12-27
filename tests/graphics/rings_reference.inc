/* Numerical decisions from mfws.c at ef59039 with native BO allocation removed. */
#define VB_SIZE (512u << 10)
#define PARAM_SIZE (148u << 10)
#define PARAM_STRIDE 1024u
#define UPLOAD_SM_SIZE (1u << 20)
#define UPLOAD_SM_CUTOFF (256u << 10)
#define UPLOAD_LG_SIZE (10u << 20)
#define BIG_CACHE_MAX (64u << 20)
#define MAX_FOREIGN 40
#define MIN2(a,b) ((a) < (b) ? (a) : (b))

enum {
   COMPACT_PARAMS = 2 * 1024,
   COMPACT_UPLOAD = COMPACT_PARAMS + 4 * PARAM_STRIDE,
   COMPACT_BYTES = 16 * 1024,
};

static uint32_t compact_used(struct pectin_usage used)
{
   if (used.small)
      return MIN2(COMPACT_UPLOAD + used.small, COMPACT_BYTES);
   if (used.params)
      return MIN2(COMPACT_PARAMS + used.params, COMPACT_UPLOAD);
   return MIN2(used.vertex, COMPACT_PARAMS);
}

static struct pectin_placement placement(struct pectin_usage usage, uint32_t need, bool pack_small)
{
   const bool large = !pack_small && need > UPLOAD_SM_CUTOFF;
   const uint32_t used = large ? usage.large : usage.small;
   const uint32_t cap = large ? UPLOAD_LG_SIZE : UPLOAD_SM_SIZE;
   if (!need || need > cap - used)
      return (struct pectin_placement){0};
   const bool compact = !large && used + need <= COMPACT_BYTES - COMPACT_UPLOAD;
   return (struct pectin_placement){true, large, compact, used + (compact ? COMPACT_UPLOAD : 0)};
}

static uint32_t capacity(uint64_t need)
{
   if (need == 0 || need > BIG_CACHE_MAX)
      return 0;
   uint32_t alloc_sz = (uint32_t)((need + ((4u << 20) - 1u)) & ~((4u << 20) - 1u));
   if (alloc_sz > BIG_CACHE_MAX)
      alloc_sz = BIG_CACHE_MAX;
   return alloc_sz;
}
