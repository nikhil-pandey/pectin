/* Run the original dispatch planner and submit loop against the Rust archive.
 * Retain only the fields of the native pipeline and command that they access. */
#define PECTIN_COMPILER_COMPARISON 1
#include "graphics/compiler/mfcs.h"
#include "graphics/compiler/mfcs_dispatch.h"
#include "graphics/compiler/mfcs_shadow.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

#define V3D_MAX_WG 256u
#define MFCS_MAX_COARSEN_WG 1024u
#define CS_SLICE_US 20000.0f

struct variant_key {
   uint32_t local[3], whole[3];
   uint8_t bounded, coarsened;
};
struct mf_compute_pipeline {
   uint32_t local_size[3];
};
struct variant {
   struct variant_key key;
   struct mf_compute_pipeline cp;
   float us_per_wg, peak_us;
   bool uneven;
};
struct mfcs_pipeline {
   bool retile_ok, coarsen_ok, has_barrier;
   struct variant variants[8];
   unsigned count;
};
struct mf_compute_dispatch {
   const struct mf_compute_pipeline *pipeline;
   uint32_t base_x, base_y, base_z, wg_x, wg_y, wg_z;
   bool not_first, not_last;
};

static struct variant *
get_variant(struct mfcs_pipeline *p, const struct variant_key *key, char *err, size_t err_size)
{
   (void)err;
   (void)err_size;
   assert(p->count < 8);
   struct variant *v = &p->variants[p->count++];
   v->key = *key;
   return v;
}

static struct {
   struct pectin_cs_slice slices[4096];
   unsigned count, fail_at;
} g_dev;

static bool
mf_compute_run(void *device, const struct mf_compute_dispatch *d)
{
   assert(device == &g_dev && g_dev.count < 4096);
   g_dev.slices[g_dev.count++] = (struct pectin_cs_slice){
      .base = { d->base_x, d->base_y, d->base_z }, .groups = { d->wg_x, d->wg_y, d->wg_z },
      .not_first = d->not_first, .not_last = d->not_last,
   };
   return g_dev.count != g_dev.fail_at;
}

static uint64_t
elapsed(unsigned index)
{
   static const uint64_t samples[] = { 0, 80, 81, 82, 187, 93, 212, 719 };
   return samples[index % 8];
}

static uint64_t
rp_last_job_us(void)
{
   return elapsed(g_dev.count - 1);
}

#include "reference.inc"

static unsigned plans, runs, submitted;

static void
compare_plan(struct mfcs_pipeline p, const uint32_t groups[3], const uint32_t threads[3], const uint32_t *grid)
{
   const struct pectin_cs_plan rust = pectin_cs_plan(cs_size(groups), cs_size(threads),
      grid ? cs_size(grid) : (struct pectin_cs_size){0}, grid != NULL, p.retile_ok, p.coarsen_ok, p.has_barrier);
   struct variant_key key = { .bounded = grid != NULL };
   bool ok = choose_local(&p, threads, key.local, &key.coarsened);
   ++plans;
   assert(ok == (rust.whole[0] != 0));
   if (!ok)
      return;
   memcpy(key.whole, key.local, sizeof(key.whole));
   assert(!memcmp(key.whole, rust.whole, sizeof(key.whole)));
   uint32_t wg[3];
   for (unsigned i = 0; i < 3; ++i) {
      wg[i] = groups[i] * (key.coarsened ? 1 : threads[i] / key.local[i]);
      assert(wg[i] == rust.groups[i]);
      assert(rust.grid[i] == (grid ? grid[i] : groups[i] * threads[i]));
   }
   struct cs_box boxes[8];
   unsigned count = cs_boxes(&p, &key, wg, grid, boxes, NULL, 0);
   assert(count == rust.count && p.count == count);
   for (unsigned i = 0; i < count; ++i) {
      const struct pectin_cs_box *box = &rust.boxes[i];
      const struct variant_key *k = &boxes[i].v->key;
      assert(!memcmp(boxes[i].groups, box->groups, sizeof(box->groups)));
      assert(!memcmp(boxes[i].first, box->first, sizeof(box->first)));
      assert(!memcmp(k->local, box->local, sizeof(box->local)));
      assert(k->coarsened == box->coarsened && k->bounded == box->bounded);
   }
}

static bool
submit(void *context, struct pectin_cs_slice slice, uint64_t *us)
{
   unsigned *index = context;
   assert(*index < g_dev.count);
   assert(!memcmp(&slice, &g_dev.slices[*index], sizeof(slice)));
   *us = elapsed(*index);
   ++*index;
   return *index != g_dev.fail_at;
}

static void
compare_run(const uint32_t groups[3], bool uneven, float estimate, float peak, unsigned fail_at)
{
   struct variant v = { .cp.local_size = { 16, 4, 4 }, .uneven = uneven, .us_per_wg = estimate, .peak_us = peak };
   struct cs_box box = { .first = { 2, 11, 7 }, .v = &v };
   memcpy(box.groups, groups, sizeof(box.groups));
   struct mf_compute_dispatch d = {0};
   g_dev.count = 0;
   g_dev.fail_at = fail_at;
   uint64_t us = 0;
   unsigned count = 0;
   bool ok = cs_run_sliced(&box, &d, &us, &count);

   struct pectin_cs_box region = {0};
   memcpy(region.groups, box.groups, sizeof(box.groups));
   memcpy(region.first, box.first, sizeof(box.first));
   unsigned index = 0;
   struct pectin_cs_result rust = pectin_cs_run(region, cs_size(v.cp.local_size), uneven, estimate, peak,
                                                submit, &index, cs_decay);
   assert(ok == rust.ok && us == rust.us && count == rust.slices && count == index);
   assert(v.us_per_wg == rust.us_per_wg && v.peak_us == rust.peak_us);
   ++runs;
   submitted += count;
}

/* Dimension, length and placement rules in mfcs.c at 37aced6. */
static void
compare_memory(void)
{
   const uint32_t sizes[] = {0, 1, 15, 16, 17, 32752, 32768, 32769, UINT32_MAX};
   for (unsigned i = 0; i < 65536; ++i) {
      const struct pectin_cs_size threads = {{i % 33, i % 31, 1}};
      struct pectin_image_block b = {
         .width = i & 1 ? i % 1031 : 0, .height = i & 2 ? i % 1027 : 0,
         .min_width = i & 4 ? 8 : 0, .min_height = i & 8 ? 16 : 0,
         .pixel_bytes = i & 16 ? 4 : 0, .base = i % 53, .tile = i & 32,
      };
      const uint32_t mask = i & 64 ? 1u << (i % 31) : i & 128 ? 0x40000005u : 0;
      uint32_t bound[31], required[31];
      for (unsigned n = 0; n < 31; ++n) {
         bound[n] = sizes[(i + n) % 9];
         required[n] = i & 256 ? n + 1 : 0;
      }
      uint32_t own = i % 300;
      struct pectin_cs_memory m = pectin_cs_memory(b, threads, own, mask, bound, required);
      if (b.tile && (!b.width || !b.height)) {
         assert(m.status == PECTIN_CS_TILE_SIZE);
         continue;
      }
      if (b.pixel_bytes || b.tile) {
         uint32_t w = b.width ? b.width : threads.axis[0], h = b.height ? b.height : threads.axis[1];
         if (b.min_width > w) w = b.min_width;
         if (b.min_height > h) h = b.min_height;
         assert(m.width == w && m.height == h);
         if (!w || !h || w > 1024 || h > 1024) {
            assert(m.status == PECTIN_CS_DIMENSIONS);
            continue;
         }
         if (b.pixel_bytes) {
            own = b.base + ((w * h * b.pixel_bytes + 15u) & ~15u);
            assert(pectin_image_end(b.base, w, h, b.pixel_bytes) == own);
         }
      } else {
         assert(!m.width && !m.height);
      }
      uint32_t total = (own + 15u) & ~15u, status = PECTIN_CS_READY;
      for (unsigned n = 0; n < 31; ++n) {
         if (!(mask & (1u << n))) {
            assert(!m.lengths[n]);
            continue;
         }
         uint32_t len = bound[n] < required[n] ? required[n] : bound[n];
         if (!len) {
            status = PECTIN_CS_LENGTH;
            assert(m.slot == n);
            break;
         }
         len = (len + 15u) & ~15u;
         total += len;
         if (len > 32768 || total > 32768) {
            status = PECTIN_CS_LIMIT;
            assert(m.slot == n && m.length == len);
            break;
         }
         assert(m.lengths[n] == len);
      }
      assert(m.status == status && m.total == total);
      if (status == PECTIN_CS_READY) {
         struct pectin_cs_placement layout = pectin_cs_place(own + 16, m.lengths);
         uint32_t offset = (own + 16 + 15u) & ~15u;
         for (unsigned n = 0; n < 31; ++n) {
            assert(layout.offsets[n] == offset);
            offset += m.lengths[n];
         }
         assert(layout.total == offset);
      }
   }
}

/* Scratch decisions in mfcs_dispatch at c4ebfd5. Four consecutive
 * declarations exercise alignment, exhausted space and shared zeroes. */
static void
compare_buffers(void)
{
   const uint32_t lengths[] = { 1, 255, 256, 257, 4096, 56832, 56833, 60928, 60929, UINT32_MAX };
   unsigned checked = 0;
   for (unsigned i = 0; i < sizeof(lengths) / sizeof(lengths[0]); ++i) {
      for (unsigned sequence = 0; sequence < 4096; ++sequence) {
         struct pectin_cs_scratch scratch = { .next = 4512 };
         uint32_t next = 4608, zero = 0;
         for (unsigned slot = 0; slot < 4; ++slot) {
            const unsigned kind = (sequence >> (3 * slot)) & 7;
            const bool client = kind == 3 || kind == 4;
            const bool used = kind != 0, written = kind == 2 || kind == 4;
            const uint32_t bytes = kind == 5 ? 1 : kind == 6 ? 4096 : kind == 7 ? lengths[i] : 0;
            const uint32_t offset = 29 * slot, size = kind == 3 ? 0 : 89;
            const struct pectin_cs_binding b = pectin_cs_buffer(&scratch, bytes, client, offset, size, used, written);
            checked++;
            if (bytes) {
               if (bytes > 65536u - next) {
                  assert(b.action == PECTIN_CS_TOO_LARGE);
                  break;
               }
               assert(b.action == PECTIN_CS_COPY && b.offset == next && b.size == bytes);
               next = (next + bytes + 255) & ~255u;
            } else if (client) {
               assert(b.action == PECTIN_CS_CLIENT && b.offset == offset && b.size == size);
            } else if (!written && (!used || zero || next + 4096 <= 65536)) {
               if (used && !zero) {
                  assert(b.action == PECTIN_CS_CLEAR);
                  zero = next;
                  next += 4096;
               } else {
                  assert(b.action == PECTIN_CS_REUSE);
               }
               assert(b.offset == zero && b.size == 4096);
            } else {
               assert(b.action == PECTIN_CS_UNBOUND);
               break;
            }
            assert(((scratch.next + 255) & ~255u) == next && scratch.zero == zero);
         }
      }
   }
   printf("PASS %u compute buffer bindings\n", checked);
}

static void
check_usage(void)
{
   static const char *const names[] = { NULL, "shared_atomic", "shuffle", "ballot", "vote_any",
      "quad_broadcast", "load_subgroup_size", "other", "shared_subgroup" };
   unsigned checked = 0;
   for (unsigned flags = 0; flags < 32; flags++) {
      for (unsigned index = 0; index < 96; index++) {
         struct pectin_cs_usage u = pectin_cs_usage(flags & 1, flags & 2);
         assert(u.retile_ok == !(flags & 3) && u.coarsen_ok);
         pectin_cs_barriers(&u, flags & 4, flags & 8, flags & 16);
         pectin_cs_barriers(&u, false, false, false);
         assert(u.has_barrier == !!(flags & 4) && u.bar_in_loop == !!(flags & 8));
         assert(u.bar_if_phi == !!(flags & 16) && u.coarsen_ok == !(flags & 16));
         const uint32_t bit = 1u << (index & 31);
         pectin_cs_track(&u, PECTIN_CS_QUERY, true, index, 0, NULL);
         assert(u.tex_query_mask == bit && !u.tex_read_mask && !u.smp_mask);
         pectin_cs_track(&u, PECTIN_CS_FETCH, true, index, 0, NULL);
         assert(u.tex_read_mask == bit && !u.smp_mask);
         pectin_cs_track(&u, PECTIN_CS_SAMPLE, true, index + 1, index + 2, NULL);
         assert(u.tex_read_mask == (bit | (1u << ((index + 1) & 31))) && u.smp_mask == (1u << ((index + 2) & 31)));
         pectin_cs_track(&u, PECTIN_CS_IMAGE_STORE, false, index, 0, NULL);
         assert(!u.tex_write_mask);
         pectin_cs_track(&u, PECTIN_CS_IMAGE_STORE, true, index, 0, NULL);
         assert(u.tex_write_mask == bit);
         pectin_cs_track(&u, PECTIN_CS_BUFFER_READ, flags & 1, index, 0, NULL);
         assert(!u.buf_write_mask && u.buf_used_mask == (flags & 1 ? bit : UINT32_MAX));
         pectin_cs_track(&u, PECTIN_CS_BUFFER_WRITE, flags & 2, index, 0, NULL);
         assert(u.buf_write_mask == (flags & 2 ? bit : UINT32_MAX));
         assert(u.buf_used_mask == ((flags & 3) == 3 ? bit : UINT32_MAX));
         const unsigned n = index % 9;
         pectin_cs_track(&u, PECTIN_CS_OTHER, false, 0, 0, names[n]);
         assert(u.has_subgroup == (n >= 2 && n != 7));
         assert(u.retile_ok == (!(flags & 3) && (n == 0 || n == 7)));
         pectin_cs_track(&u, PECTIN_CS_LOCAL, false, 0, 0, NULL);
         assert(!u.retile_ok);
         pectin_cs_track(&u, PECTIN_CS_SUBGROUP, false, 0, 0, NULL);
         assert(!u.retile_ok && u.has_subgroup);
         checked++;
      }
   }
   printf("PASS %u resource and barrier sequences\n", checked);
}

/* Record callback order and accumulated timing across the workgroup boxes.
 * A failed setup may already own shadows. A failed box counts its last slice. */
struct completion_trace {
   unsigned fail_at, calls, count;
   unsigned events[72];
   struct pectin_cs_result recorded;
};

static void
trace_step(void *data, uint8_t step, uint32_t index, struct pectin_cs_result total)
{
   struct completion_trace *trace = data;
   assert(trace->count < 72 && index < 16);
   trace->events[trace->count++] = 16 * step + index;
   if (step == CS_RECORD)
      trace->recorded = total;
}

static struct pectin_cs_result
trace_box(void *data, uint32_t index)
{
   struct completion_trace *trace = data;
   assert(index == trace->calls && index < 8);
   trace->calls++;
   trace_step(data, 255, index, (struct pectin_cs_result){0});
   return (struct pectin_cs_result){.us = 100 + index, .slices = 2, .us_per_wg = 3 + index,
                                     .peak_us = 8 + index, .ok = index != trace->fail_at};
}

static void
compare_completion(void)
{
   for (unsigned i = 0; i < 8192; ++i) {
      const bool ready = i & 1, logging = i & 2;
      const unsigned boxes = 1 + ((i >> 2) & 7), shadows = (i >> 5) % 17;
      const uint32_t writes = (i * 2654435761u) & 0xffffu, used = writes | (i >> 2);
      struct completion_trace trace = {.fail_at = (i >> 9) & 15};
      const bool ok = pectin_cs_finish(ready, boxes, shadows, writes, used, logging, &trace, trace_box, trace_step);
      assert(ok == (ready && trace.fail_at >= boxes));
      unsigned at = 0;
      if (ready) {
         assert(trace.events[at++] == 16 * CS_BEGIN);
         const unsigned runs = ok ? boxes : trace.fail_at + 1;
         for (unsigned j = 0; j < runs; ++j)
            assert(trace.events[at++] == 16 * 255 + j);
         assert(trace.events[at++] == 16 * CS_RECORD);
         assert(trace.recorded.ok == ok && trace.recorded.slices == 2 * runs);
         assert(trace.recorded.us == 100 * runs + runs * (runs - 1) / 2);
         assert(trace.recorded.us_per_wg == 2 + runs && trace.recorded.peak_us == 7 + runs);
      }
      for (unsigned j = 0; j < shadows; ++j)
         assert(trace.events[at++] == 16 * CS_RELEASE_SHADOW + j);
      assert(trace.events[at++] == 16 * CS_FREE_BUFFERS);
      if (ok) {
         for (unsigned j = 0; j < 16; ++j)
            if (writes & (1u << j))
               assert(trace.events[at++] == 16 * CS_INVALIDATE + j);
         if (logging) {
            assert(trace.events[at++] == 16 * CS_LOG_DISPATCH);
            for (unsigned j = 0; j < 16; ++j)
               if (used & (1u << j))
                  assert(trace.events[at++] == 16 * CS_LOG_TEXTURE + j);
         }
      } else {
         assert(trace.events[at++] == 16 * CS_LOG_ERROR);
      }
      assert(at == trace.count);
   }
   puts("PASS 8192 compute completion traces");
}

struct preparation_trace {
   unsigned drains, buffers, textures, boxes, fail_at;
   bool pending;
   struct pectin_cs_usage usage;
};

static bool
prepare_step(void *context, uint8_t step, uint32_t index, bool read_only)
{
   struct preparation_trace *t = context;
   const struct pectin_cs_usage *u = &t->usage;
   switch (step) {
   case CS_DRAIN:
      assert(!t->buffers && !t->textures && !t->boxes);
      t->drains++;
      break;
   case CS_WAIT_BUFFER:
      assert(!t->textures && !t->boxes && index == t->buffers && index < 31);
      assert(read_only == !!(u->buf_used_mask & ~u->buf_write_mask & (1u << index)));
      t->buffers++;
      break;
   case CS_WAIT_TEXTURE:
      assert(t->buffers == 31 && !t->boxes && index == t->textures && index < 16);
      assert(read_only == !!(u->tex_read_mask & ~u->tex_write_mask & (1u << index)));
      t->textures++;
      break;
   case CS_COMPILE_BOX:
      assert(index == t->boxes && t->textures == (t->pending ? 16 : 0));
      t->boxes++;
      return index != t->fail_at;
   default: assert(false);
   }
   return true;
}

static void
compare_preparation(void)
{
   for (unsigned i = 0; i < 4096; ++i) {
      const unsigned boxes = 1 + ((i >> 2) & 7);
      const bool queued = i & 2;
      struct preparation_trace t = {
         .pending = i & 1, .fail_at = (i >> 5) & 15,
         .usage = {
            .buf_used_mask = i * 2246822519u, .buf_write_mask = (i >> 1) * 2654435761u,
            .tex_read_mask = i * 89u, .tex_write_mask = (i >> 1) * 433u,
            .retile_ok = i & 512, .coarsen_ok = i & 1024, .has_subgroup = i & 2048,
         },
      };
      const bool ok = pectin_cs_preflight(t.usage, t.pending, queued, boxes, &t, prepare_step);
      assert(ok == (t.fail_at >= boxes) && t.boxes == (ok ? boxes : t.fail_at + 1));
      assert(t.drains == (t.pending && !queued) && t.buffers == (t.pending ? 31 : 0));
      assert(t.textures == (t.pending ? 16 : 0));
      const bool wide = t.usage.retile_ok || (t.usage.coarsen_ok && !t.usage.has_subgroup);
      const struct mfcs_properties properties = pectin_cs_properties(&t.usage, 0, 0, 0, 0);
      assert(properties.advertised == (wide ? 1024 : 256));
      assert(properties.capacity == (t.usage.retile_ok || t.usage.coarsen_ok ? 1024 : 256));
   }
   puts("PASS 4096 compute preparation traces");
}

/* Exercise the handoff between preparation, binding and completion in
 * mfcs_dispatch at 203d427. The second unit reuses the first unit's
 * base level. Only the third needs the complete mip chain. */
struct binding_trace {
   struct completion_trace completion;
   struct preparation_trace preparation;
   struct pectin_cs_result box;
   unsigned bound, storage, units;
   bool used, fail_acquire;
};

static bool
bind_prepare(void *data, uint8_t step, uint32_t index, bool read_only)
{
   struct binding_trace *t = data;
   return prepare_step(&t->preparation, step, index, read_only);
}

static uint32_t
bind_params(void *data, uint32_t used)
{
   struct binding_trace *t = data;
   assert(t->preparation.boxes == 2 && used == 0x8003);
   return 3;
}

static struct pectin_cs_buffer_input
read_buffer(void *data, uint32_t index)
{
   struct binding_trace *t = data;
   assert(index == (t->bound ? 30 : 1));
   if (index == 1)
      return (struct pectin_cs_buffer_input){.client = true, .offset = 9, .size = 88};
   return (struct pectin_cs_buffer_input){.bytes = 15};
}

static void
bind_buffer(void *data, uint32_t index, struct pectin_cs_binding b)
{
   struct binding_trace *t = data;
   if (t->bound++ == 0)
      assert(index == 1 && b.action == PECTIN_CS_CLIENT && b.offset == 9 && b.size == 88);
   else
      assert(index == 30 && b.action == PECTIN_CS_COPY && b.offset == 4608 && b.size == 15);
}

static void
bind_storage(void *data, uint32_t index)
{
   struct binding_trace *t = data;
   assert(t->bound == 2 && index == (t->storage ? 15 : 0));
   t->storage++;
}

static bool
bind_used(void *data)
{
   struct binding_trace *t = data;
   assert(t->storage == 2 && !t->used);
   t->used = true;
   return true;
}

static bool
read_view(void *data, uint32_t unit, uint32_t used, struct pectin_job_view *view)
{
   struct binding_trace *t = data;
   assert(t->used && unit == t->units && used == 0x8003);
   *view = (struct pectin_job_view){.handle = 5, .levels = 4};
   return unit == 2;
}

static bool
bind_unit(void *data, uint32_t unit, uint32_t slot, bool acquire, uint32_t levels)
{
   struct binding_trace *t = data;
   assert(unit == t->units && slot == (unit == 2) && acquire == (unit != 1));
   assert(levels == (unit == 2 ? 4 : 1));
   t->units++;
   return !(unit == 2 && t->fail_acquire);
}

static bool
publish_bindings(void *data, uint64_t read_only, uint32_t units)
{
   struct binding_trace *t = data;
   assert(t->units == 3 && units == (t->fail_acquire ? 0 : 3));
   assert(read_only == ((1ull << 30) | (1ull << 47)));
   return false;
}

/* Reproduce trace_box's two slices through the scheduler. The final group
 * takes the expected per-group time plus the 80 us submission overhead. */
static bool
submit_binding(void *data, struct pectin_cs_slice slice, uint64_t *us)
{
   const struct pectin_cs_result *box = data;
   const uint64_t last = 80 + (uint64_t)box->us_per_wg;
   *us = slice.not_last ? box->us - last : last;
   return box->ok;
}

static struct pectin_cs_launch
select_binding_box(void *data, uint32_t index)
{
   struct binding_trace *t = data;
   t->box = trace_box(data, index);
   const uint32_t first = (uint32_t)(CS_SLICE_US / t->box.us_per_wg);
   return (struct pectin_cs_launch){
      .region.groups = {first + 1, 1, 1}, .physical.axis = {1, 1, 1},
      .us_per_wg = t->box.us_per_wg, .peak_us = t->box.peak_us,
      .context = &t->box, .submit = submit_binding,
   };
}

static void
record_binding_box(void *data, uint32_t index, struct pectin_cs_result result)
{
   struct binding_trace *t = data;
   assert(index + 1 == t->completion.calls);
   assert(result.ok == t->box.ok && result.us == t->box.us && result.slices == t->box.slices);
   assert(result.us_per_wg == t->box.us_per_wg && result.peak_us == t->box.peak_us);
}

static void
compare_bindings(void)
{
   static const struct pectin_cs_operations ops = {
      .buffer = read_buffer, .bind_buffer = bind_buffer,
      .bind_used = bind_used,
      .publish = publish_bindings, .select_box = select_binding_box, .record_box = record_binding_box,
      .finish = trace_step,
   };
   for (unsigned i = 0; i < 3; ++i) {
      struct binding_trace t = {
         .preparation = {.fail_at = i == 0 ? 1 : 2}, .completion = {.fail_at = 2}, .fail_acquire = i == 1,
      };
      const struct pectin_cs_usage usage = {.tex_query_mask = 2, .tex_write_mask = 1, .tex_read_mask = 0x8001};
      const uint8_t result = pectin_cs_dispatch_locked(usage, 0x40000002, true, false, false, 2, &t, &ops,
                                                       bind_prepare, bind_storage, bind_params, read_view, bind_unit);
      if (i == 0) {
         assert(result == PECTIN_CS_NO_VARIANT && !t.bound && !t.completion.count);
         continue;
      }
      assert(result == (t.fail_acquire ? PECTIN_CS_FAILED : PECTIN_CS_COMPLETE));
      struct completion_trace expected = {.fail_at = 2};
      pectin_cs_finish(!t.fail_acquire, 2, t.fail_acquire ? 1 : 2, 1, 0x8003, false,
                       &expected, trace_box, trace_step);
      assert(expected.count == t.completion.count && !memcmp(expected.events, t.completion.events, sizeof(expected.events)));
   }
}

/* Compute pipeline and cache lifetimes from mfcs.c at 585ce2e. */
struct pipeline_trace {
   uint8_t steps[12], count, fail;
};

static bool
pipeline_step(void *data, uint8_t step)
{
   struct pipeline_trace *t = data;
   assert(t->count < sizeof(t->steps));
   t->steps[t->count++] = step;
   return step != t->fail;
}

static void
compare_creation(void)
{
   static const uint8_t success[] = {
      CS_PIPELINE_DUMP, CS_PIPELINE_ALLOCATE, CS_PIPELINE_TRANSLATE, CS_PIPELINE_IS_KERNEL,
      CS_PIPELINE_SCAN, CS_PIPELINE_PRINT_SHADER, CS_PIPELINE_LOG,
   };
   struct pipeline_trace t = {.fail = UINT8_MAX};
   assert(pectin_test_cs_create(true, &t, pipeline_step));
   assert(t.count == sizeof(success) && !memcmp(t.steps, success, sizeof(success)));
   t = (struct pipeline_trace){.fail = CS_PIPELINE_SCAN};
   assert(pectin_test_cs_create(true, &t, pipeline_step));
   assert(t.count == 6 && !memcmp(t.steps, success, 5) && t.steps[5] == CS_PIPELINE_LOG);
   t = (struct pipeline_trace){.fail = CS_PIPELINE_IS_KERNEL};
   assert(!pectin_test_cs_create(true, &t, pipeline_step));
   assert(t.count == 7 && !memcmp(t.steps, success, 4) && t.steps[4] == CS_PIPELINE_WRONG_STAGE &&
          t.steps[5] == CS_PIPELINE_RELEASE_SHADER && t.steps[6] == CS_PIPELINE_FREE);
   t = (struct pipeline_trace){.fail = CS_PIPELINE_TRANSLATE};
   assert(!pectin_test_cs_create(true, &t, pipeline_step));
   assert(t.count == 4 && !memcmp(t.steps, success, 3) && t.steps[3] == CS_PIPELINE_FREE);
   t = (struct pipeline_trace){.fail = CS_PIPELINE_ALLOCATE};
   assert(!pectin_test_cs_create(true, &t, pipeline_step));
   assert(t.count == 2 && !memcmp(t.steps, success, 2));
   t = (struct pipeline_trace){0};
   assert(!pectin_test_cs_create(false, &t, pipeline_step));
   assert(t.count == 1 && t.steps[0] == CS_PIPELINE_NO_BACKEND);
}

struct variant_trace {
   struct pipeline_trace trace;
   uint8_t failed[PECTIN_CS_KEY_BYTES], compiled[PECTIN_CS_KEY_BYTES];
   unsigned visited;
};

static const uint8_t *
next_variant(void *data, bool *compiled)
{
   struct variant_trace *t = data;
   if (t->visited == 2)
      return NULL;
   *compiled = t->visited++ == 1;
   return *compiled ? t->compiled : t->failed;
}

static bool
cache_step(void *data, uint8_t step, uint32_t serial)
{
   assert(serial == (step == CS_CACHE_INSERT ? 3 : 0));
   return pipeline_step(data, step);
}

static struct pectin_cs_variant
describe_variant(void *data)
{
   return (struct pectin_cs_variant){.whole = {1, 1, 1}, .local = {1, 1, 1}};
}

enum { TRACE_PREPARE = 128 };

static bool
prepare_variant(void *data, struct pectin_cs_step step)
{
   assert(step.stage == CS_WORKGROUP);
   return pipeline_step(data, TRACE_PREPARE);
}

static void
compare_variant_cache(void)
{
   struct variant_trace t = {.trace.fail = UINT8_MAX};
   const uint8_t key[PECTIN_CS_KEY_BYTES] = {0};
   for (unsigned byte = 0; byte < sizeof(key); ++byte) {
      t.failed[byte] = 1;
      t.visited = 0;
      assert(pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
      assert(t.visited == 2 && !t.trace.count);
      t.failed[byte] = 0;
   }
   t.visited = 0;
   assert(!pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   assert(t.visited == 1 && t.trace.count == 1 && t.trace.steps[0] == CS_CACHE_PREVIOUS_FAILURE);

   t.failed[0] = t.compiled[0] = 1;
   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = CS_CACHE_INSERT};
   assert(!pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   assert(t.trace.count == 1 && t.trace.steps[0] == CS_CACHE_INSERT);
   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = CS_CACHE_LOWER};
   assert(!pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   const uint8_t discarded[] = {CS_CACHE_INSERT, CS_CACHE_LOWER, CS_CACHE_DISCARD};
   assert(t.trace.count == sizeof(discarded) && !memcmp(t.trace.steps, discarded, sizeof(discarded)));
   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = TRACE_PREPARE};
   assert(!pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   const uint8_t rejected[] = {CS_CACHE_INSERT, CS_CACHE_LOWER, TRACE_PREPARE, CS_CACHE_DISCARD};
   assert(t.trace.count == sizeof(rejected) && !memcmp(t.trace.steps, rejected, sizeof(rejected)));
   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = CS_CACHE_HAS_SHARED};
   assert(pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   const uint8_t plain[] = {CS_CACHE_INSERT, CS_CACHE_LOWER, TRACE_PREPARE, CS_CACHE_HAS_SHARED, CS_CACHE_COMPILE};
   assert(t.trace.count == sizeof(plain) && !memcmp(t.trace.steps, plain, sizeof(plain)));
   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = CS_CACHE_COMPILE};
   assert(!pectin_cs_get_variant(key, 2, &t, next_variant, cache_step, describe_variant, prepare_variant));
   const uint8_t consumed[] = {
      CS_CACHE_INSERT, CS_CACHE_LOWER, TRACE_PREPARE, CS_CACHE_HAS_SHARED, CS_CACHE_PACK, CS_CACHE_COMPILE,
   };
   assert(t.trace.count == sizeof(consumed) && !memcmp(t.trace.steps, consumed, sizeof(consumed)));

   t.visited = 0;
   t.trace = (struct pipeline_trace){.fail = UINT8_MAX};
   pectin_cs_release_variants(&t, next_variant, cache_step);
   const uint8_t released[] = {CS_CACHE_FREE, CS_CACHE_DESTROY, CS_CACHE_FREE};
   assert(t.trace.count == sizeof(released) && !memcmp(t.trace.steps, released, sizeof(released)));
}

int
main(void)
{
   compare_creation();
   compare_variant_cache();
   compare_preparation();
   compare_completion();
   compare_bindings();
   check_usage();
   compare_memory();
   compare_buffers();
   static const uint32_t sizes[][3] = {
      {1, 1, 1}, {4, 4, 4}, {16, 8, 2}, {32, 16, 1}, {32, 32, 1}, {257, 1, 1},
      {1024, 1, 1}, {1025, 1, 1}, {33, 9, 5}, {5, 13, 3}, {8, 8, 16},
   };
   for (unsigned flags = 0; flags < 8; ++flags) {
      struct mfcs_pipeline p = { .retile_ok = flags & 1, .coarsen_ok = flags & 2, .has_barrier = flags & 4 };
      for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
         const uint32_t *threads = sizes[i];
         for (unsigned mask = 0; mask < 8; ++mask) {
            const uint32_t groups[3] = { mask & 1 ? 1 : 5, mask & 2 ? 1 : 7, mask & 4 ? 1 : 3 };
            compare_plan(p, groups, threads, NULL);
            for (unsigned partial = 0; partial < 8; ++partial) {
               uint32_t grid[3];
               for (unsigned axis = 0; axis < 3; ++axis)
                  grid[axis] = groups[axis] * threads[axis] - ((partial >> axis) & 1) * (threads[axis] / 2);
               compare_plan(p, groups, threads, grid);
            }
         }
      }
   }

   static const uint32_t shapes[][3] = {
      {1, 1, 1}, {4, 1, 1}, {5, 1, 1}, {13, 7, 3}, {31, 33, 1}, {16, 16, 4}, {41, 5, 5},
   };
   static const float costs[][2] = { {0, 0}, {0.25f, 0.25f}, {13.1f, 512}, {312.7f, 200001}, {30000, 40000} };
   for (unsigned i = 0; i < sizeof(shapes) / sizeof(shapes[0]); ++i)
      for (unsigned j = 0; j < sizeof(costs) / sizeof(costs[0]); ++j)
         for (unsigned uneven = 0; uneven < 2; ++uneven)
            for (unsigned fail = 0; fail < 4; ++fail)
               compare_run(shapes[i], uneven, costs[j][0], costs[j][1], fail);

   /* Exercise each 16-bit axis limit and the cap on workgroups per submission. */
   compare_run((uint32_t[]){ 65536, 2, 1 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 1, 65536, 2 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 1, 1, 65536 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 4096, 1024, 3 }, false, 0.001f, 0, 0);
   printf("PASS %u dispatch plans, %u runs, %u slices\n", plans, runs, submitted);
}
