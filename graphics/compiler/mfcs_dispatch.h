/* Private interface for the Metal compute dispatch planner. */
#ifndef PECTIN_MFCS_DISPATCH_H
#define PECTIN_MFCS_DISPATCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum {
   PECTIN_CS_QUERY, PECTIN_CS_FETCH, PECTIN_CS_SAMPLE, PECTIN_CS_BUFFER_READ, PECTIN_CS_BUFFER_WRITE,
   PECTIN_CS_IMAGE_STORE, PECTIN_CS_LOCAL, PECTIN_CS_SUBGROUP, PECTIN_CS_OTHER,
};

struct pectin_cs_usage {
   uint32_t buf_used_mask, buf_write_mask;
   uint32_t tex_read_mask, tex_write_mask, tex_query_mask, smp_mask;
   bool retile_ok, coarsen_ok, has_subgroup, has_barrier, bar_in_loop, bar_if_phi;
};

_Static_assert(sizeof(struct pectin_cs_usage) == 32 && _Alignof(struct pectin_cs_usage) == 4 &&
               offsetof(struct pectin_cs_usage, buf_used_mask) == 0 &&
               offsetof(struct pectin_cs_usage, buf_write_mask) == 4 &&
               offsetof(struct pectin_cs_usage, tex_read_mask) == 8 &&
               offsetof(struct pectin_cs_usage, tex_write_mask) == 12 &&
               offsetof(struct pectin_cs_usage, tex_query_mask) == 16 &&
               offsetof(struct pectin_cs_usage, smp_mask) == 20 &&
               offsetof(struct pectin_cs_usage, retile_ok) == 24 &&
               offsetof(struct pectin_cs_usage, coarsen_ok) == 25 &&
               offsetof(struct pectin_cs_usage, has_subgroup) == 26 &&
               offsetof(struct pectin_cs_usage, has_barrier) == 27 &&
               offsetof(struct pectin_cs_usage, bar_in_loop) == 28 &&
               offsetof(struct pectin_cs_usage, bar_if_phi) == 29, "pectin_cs_usage");

struct pectin_cs_usage pectin_cs_usage(uint32_t shared_size, uint32_t buffers);
uint32_t pectin_cs_thread_limit(struct pectin_cs_usage, bool advertised);
/* Only compilation can fail. Visit the bindings under g_lock before compiling. */
enum { CS_DRAIN, CS_WAIT_BUFFER, CS_WAIT_TEXTURE, CS_COMPILE_BOX };
bool pectin_cs_preflight(struct pectin_cs_usage, bool pending, bool queued, uint32_t boxes, void *context,
                         bool (*perform)(void *, uint8_t step, uint32_t index, bool read_only));
void pectin_cs_barriers(struct pectin_cs_usage *, bool found, bool in_loop, bool bad_jump);
void pectin_cs_track(struct pectin_cs_usage *, uint8_t access, bool fixed, uint32_t index,
                     uint32_t sampler, const char *name);

struct pectin_cs_size {
   uint32_t axis[3];
};

struct pectin_image_block {
   uint32_t width, height, min_width, min_height, pixel_bytes, base, tile;
};

enum { PECTIN_CS_READY, PECTIN_CS_TILE_SIZE, PECTIN_CS_DIMENSIONS, PECTIN_CS_LENGTH, PECTIN_CS_LIMIT };
struct pectin_cs_memory {
   uint32_t status, width, height, total, slot, length;
   uint16_t lengths[31];
};
struct pectin_cs_placement {
   uint32_t offsets[31], total;
};
_Static_assert(sizeof(struct pectin_image_block) == 28 && _Alignof(struct pectin_image_block) == 4 &&
               offsetof(struct pectin_image_block, width) == 0 && offsetof(struct pectin_image_block, height) == 4 &&
               offsetof(struct pectin_image_block, min_width) == 8 && offsetof(struct pectin_image_block, min_height) == 12 &&
               offsetof(struct pectin_image_block, pixel_bytes) == 16 && offsetof(struct pectin_image_block, base) == 20 &&
               offsetof(struct pectin_image_block, tile) == 24, "pectin_image_block");
_Static_assert(sizeof(struct pectin_cs_memory) == 88 && _Alignof(struct pectin_cs_memory) == 4 &&
               offsetof(struct pectin_cs_memory, status) == 0 && offsetof(struct pectin_cs_memory, width) == 4 &&
               offsetof(struct pectin_cs_memory, height) == 8 && offsetof(struct pectin_cs_memory, total) == 12 &&
               offsetof(struct pectin_cs_memory, slot) == 16 && offsetof(struct pectin_cs_memory, length) == 20 &&
               offsetof(struct pectin_cs_memory, lengths) == 24, "pectin_cs_memory");
_Static_assert(sizeof(struct pectin_cs_placement) == 128 && _Alignof(struct pectin_cs_placement) == 4 &&
               offsetof(struct pectin_cs_placement, offsets) == 0 && offsetof(struct pectin_cs_placement, total) == 124,
               "pectin_cs_placement");

uint32_t pectin_image_end(uint32_t base, uint32_t width, uint32_t height, uint32_t bytes);
struct pectin_cs_memory pectin_cs_memory(struct pectin_image_block block, struct pectin_cs_size threads,
                                         uint32_t shared, uint32_t mask, const uint32_t *bound, const uint32_t *required);
struct pectin_cs_placement pectin_cs_place(uint32_t shared, const uint16_t lengths[31]);

/* A single synchronous driver owns the cloned shader throughout lowering. */
struct pectin_cs_variant {
   uint32_t local[3], whole[3];
   uint32_t base, pixel_bytes;
   uint16_t width, height;
   bool bounded, coarsened, flush, buffers;
};

enum {
   CS_PARTIAL, CS_IMAGE, CS_HOIST, CS_GUARD, CS_COARSEN, CS_WORKGROUP, CS_FLUSH, CS_PLACE,
};
struct pectin_cs_step {
   uint32_t image_end;
   uint16_t physical[3];
   uint8_t stage;
};

_Static_assert(sizeof(struct pectin_cs_variant) == 40 && _Alignof(struct pectin_cs_variant) == 4 &&
               offsetof(struct pectin_cs_variant, local) == 0 && offsetof(struct pectin_cs_variant, whole) == 12 &&
               offsetof(struct pectin_cs_variant, base) == 24 && offsetof(struct pectin_cs_variant, pixel_bytes) == 28 &&
               offsetof(struct pectin_cs_variant, width) == 32 && offsetof(struct pectin_cs_variant, height) == 34 &&
               offsetof(struct pectin_cs_variant, bounded) == 36 && offsetof(struct pectin_cs_variant, coarsened) == 37 &&
               offsetof(struct pectin_cs_variant, flush) == 38 && offsetof(struct pectin_cs_variant, buffers) == 39,
               "pectin_cs_variant");
_Static_assert(sizeof(struct pectin_cs_step) == 12 && _Alignof(struct pectin_cs_step) == 4 &&
               offsetof(struct pectin_cs_step, image_end) == 0 && offsetof(struct pectin_cs_step, physical) == 4 &&
               offsetof(struct pectin_cs_step, stage) == 10, "pectin_cs_step");

uint32_t pectin_cs_forbidden(const uint8_t formats[16], uint32_t exact, uint32_t writes, uint32_t raster);
bool pectin_cs_prepare(struct pectin_cs_variant, void *context, bool (*apply)(void *, struct pectin_cs_step));

enum { CS_OFFSET_UNRELATED = -1, CS_OFFSET_UNRESOLVED = -2 };
int32_t pectin_cs_offset_slot(uint32_t base, uint64_t offset, uint32_t components);
uint32_t pectin_cs_packed_words(uint32_t components, uint32_t bits, bool full_mask,
                                uint32_t base, uint32_t alignment, uint32_t offset);

/* Start each dispatch at {CS_PARAM_BYTES, 0}. Lend the cursor exclusively
 * and process declared buffers in order. Only COPY and CLEAR write scratch. */
struct pectin_cs_scratch {
   uint32_t next, zero;
};
enum {
   PECTIN_CS_CLIENT, PECTIN_CS_COPY, PECTIN_CS_CLEAR, PECTIN_CS_REUSE, PECTIN_CS_TOO_LARGE, PECTIN_CS_UNBOUND,
};
struct pectin_cs_binding {
   uint32_t action, offset, size;
};
_Static_assert(sizeof(struct pectin_cs_scratch) == 8 && _Alignof(struct pectin_cs_scratch) == 4 &&
               offsetof(struct pectin_cs_scratch, next) == 0 && offsetof(struct pectin_cs_scratch, zero) == 4,
               "pectin_cs_scratch");
_Static_assert(sizeof(struct pectin_cs_binding) == 12 && _Alignof(struct pectin_cs_binding) == 4 &&
               offsetof(struct pectin_cs_binding, action) == 0 && offsetof(struct pectin_cs_binding, offset) == 4 &&
               offsetof(struct pectin_cs_binding, size) == 8, "pectin_cs_binding");
struct pectin_cs_binding pectin_cs_buffer(struct pectin_cs_scratch *, uint32_t bytes, bool client,
                                           uint32_t offset, uint32_t size, bool used, bool written);

/* All groups in a box run the same compiled variant. */
struct pectin_cs_box {
   uint32_t first[3], groups[3], local[3];
   uint32_t bounded, coarsened;
};

struct pectin_cs_plan {
   uint32_t whole[3];   /* whole workgroup size, zero if unsupported */
   uint32_t groups[3];  /* hardware workgroup count after retiling */
   uint32_t grid[3];    /* [[threads_per_grid]] */
   uint32_t count;
   struct pectin_cs_box boxes[8];
};

struct pectin_cs_slice {
   uint32_t base[3], groups[3];
   uint32_t not_first, not_last;
};

struct pectin_cs_result {
   uint64_t us;
   uint32_t slices;
   float us_per_wg, peak_us;
   uint32_t ok;
};

_Static_assert(sizeof(struct pectin_cs_size) == 12 && _Alignof(struct pectin_cs_size) == 4 &&
               offsetof(struct pectin_cs_size, axis) == 0, "pectin_cs_size");
_Static_assert(sizeof(struct pectin_cs_box) == 44 && _Alignof(struct pectin_cs_box) == 4 &&
               offsetof(struct pectin_cs_box, first) == 0 && offsetof(struct pectin_cs_box, groups) == 12 &&
               offsetof(struct pectin_cs_box, local) == 24 && offsetof(struct pectin_cs_box, bounded) == 36 &&
               offsetof(struct pectin_cs_box, coarsened) == 40, "pectin_cs_box");
_Static_assert(sizeof(struct pectin_cs_plan) == 392 && _Alignof(struct pectin_cs_plan) == 4 &&
               offsetof(struct pectin_cs_plan, whole) == 0 && offsetof(struct pectin_cs_plan, groups) == 12 &&
               offsetof(struct pectin_cs_plan, grid) == 24 && offsetof(struct pectin_cs_plan, count) == 36 &&
               offsetof(struct pectin_cs_plan, boxes) == 40, "pectin_cs_plan");
_Static_assert(sizeof(struct pectin_cs_slice) == 32 && _Alignof(struct pectin_cs_slice) == 4 &&
               offsetof(struct pectin_cs_slice, base) == 0 && offsetof(struct pectin_cs_slice, groups) == 12 &&
               offsetof(struct pectin_cs_slice, not_first) == 24 && offsetof(struct pectin_cs_slice, not_last) == 28,
               "pectin_cs_slice");
_Static_assert(sizeof(struct pectin_cs_result) == 24 && _Alignof(struct pectin_cs_result) == 8 &&
               offsetof(struct pectin_cs_result, us) == 0 && offsetof(struct pectin_cs_result, slices) == 8 &&
               offsetof(struct pectin_cs_result, us_per_wg) == 12 && offsetof(struct pectin_cs_result, peak_us) == 16 &&
               offsetof(struct pectin_cs_result, ok) == 20, "pectin_cs_result");

static inline struct pectin_cs_size
cs_size(const uint32_t dims[3])
{
   return (struct pectin_cs_size){ { dims[0], dims[1], dims[2] } };
}

struct pectin_cs_plan pectin_cs_plan(struct pectin_cs_size groups, struct pectin_cs_size threads,
                                      struct pectin_cs_size grid, bool bounded, bool retile_ok,
                                      bool coarsen_ok, bool has_barrier);

/* Preserve graphics/flags.sh contraction. Clang fuses this multiply-add on
 * ARM64 and rounds twice on Intel, which can change the next slice size. */
static inline float
cs_decay(float previous, float top)
{
   return previous + (top - previous) * 0.1f;
}

/* The caller owns the context. Each synchronous submission reports elapsed time on success. */
typedef bool (*pectin_cs_submit)(void *context, struct pectin_cs_slice slice, uint64_t *us);
struct pectin_cs_result pectin_cs_run(struct pectin_cs_box box, struct pectin_cs_size physical,
                                      bool uneven, float us_per_wg, float peak_us,
                                      pectin_cs_submit submit, void *context, float (*decay)(float, float));

/* Run compiled boxes synchronously under the compiler lock. The shadow
 * count includes only successfully acquired references, even on failure. */
enum {
   CS_BEGIN, CS_RECORD, CS_RELEASE_SHADOW, CS_FREE_BUFFERS, CS_INVALIDATE, CS_LOG_DISPATCH, CS_LOG_TEXTURE, CS_LOG_ERROR,
};
bool pectin_cs_finish(bool ready, uint32_t boxes, uint32_t shadows, uint32_t writes, uint32_t used, bool logging,
                      void *context, struct pectin_cs_result (*run_box)(void *, uint32_t),
                      void (*apply)(void *, uint8_t, uint32_t, struct pectin_cs_result));

#endif
