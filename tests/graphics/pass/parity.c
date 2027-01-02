/* Compare pass and view calculations using the same format answers for
 * both implementations. The native depth/stencil test decodes the actual
 * V3D transfers with the driver's full format and UIF implementation. */
#define PECTIN_COMPILER_COMPARISON 1
#include "graphics/compiler/mfcs_pass.h"
#include <assert.h>
#include <string.h>

static uint8_t
reference_target(uint32_t metal)
{
   switch (metal) {
   case 10: return MF_FORMAT_R8_UNORM;
   case 55: return MF_FORMAT_R32F;
   case 70: return MF_FORMAT_RGBA8_UNORM;
   case 115: return MF_FORMAT_RGBA16F;
   case 554: return MF_FORMAT_BGR10_XR;
   default: return UINT8_MAX;
   }
}

uint32_t
mf_format_cpp(enum mf_format format)
{
   switch (format) {
   case MF_FORMAT_S8: case MF_FORMAT_R8_UNORM: return 1;
   case MF_FORMAT_D16: return 2;
   case MF_FORMAT_RGBA16F: return 8;
   default: return 4;
   }
}

bool
mf_format_tlb_resolvable(enum mf_format format)
{
   return format != MF_FORMAT_R32F && format != MF_FORMAT_BGR10_XR;
}

static uint32_t
mf_surface_uif_size_fmt(uint32_t width, uint32_t height, enum mf_format format)
{
   return ((width * mf_format_cpp(format) + 63u) & ~63u) * ((height + 15u) & ~15u);
}

static const struct pectin_pass_formats formats = { mf_format_cpp, mf_format_tlb_resolvable, mf_surface_uif_size_fmt };

#include "reference.inc"
#include "params_reference.inc"

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))
static const uint32_t sizes[] = {0, 1, 2, 4, 15, 16, 47, 65, 256, 257, 512, 65535, 65536, UINT32_MAX};
static unsigned plans, targets, diagnostics, textures;

static void
check_target(struct pectin_pass_target target, struct pectin_pass_target expected,
             const struct mfrp_attachment *attachment, unsigned index, const char *message)
{
   assert(!memcmp(&target, &expected, sizeof(expected)));
   targets++;
   if (message[0]) {
      struct pectin_pass_diagnostic error = pectin_pass_diagnostic(&target, attachment, index);
      assert(!strcmp(message, error.text));
      diagnostics++;
   }
}

static void
check_attachment(struct pectin_pass plan, struct mfrp_attachment a, unsigned index)
{
   char message[256] = "";
   struct pectin_pass_target expected = reference_color(&plan, &a, index, message, sizeof(message));
   struct pectin_pass_target color = pectin_pass_color(&formats, &plan, &a, index);
   check_target(color, expected, &a, index, message);
   if (color.status == PECTIN_PASS_READY) {
      expected = reference_resolve(&plan, &a, index, color.format, message, sizeof(message));
      check_target(pectin_pass_resolve(&formats, &plan, &a, color.format), expected, &a, index, message);
   }
   for (unsigned stencil = 0; stencil < 2; stencil++) {
      message[0] = 0;
      expected = reference_zs(&plan, &a, stencil, message, sizeof(message));
      check_target(pectin_pass_depth_stencil(&formats, &plan, &a, stencil), expected, &a, stencil, message);
   }
}

static void
check_attachments(void)
{
   const uint32_t pixels[] = {0, 10, 55, 70, 115, 250, 252, 253, 255, 260, 261, 554, UINT32_MAX};
   for (unsigned i = 0; i < COUNT(pixels); ++i) {
      for (unsigned j = 0; j < COUNT(pixels); ++j) {
         uint32_t depth = pixels[i], stencil = pixels[j];
         struct pectin_pass plan = pectin_pass_plan(65, 47, 1, 1, depth, stencil);
         assert(plan.has_depth == (depth && depth != 253));
         assert(plan.has_stencil == !!stencil);
         assert(plan.zs_on == !!(depth || stencil));
         assert(plan.zs_format == rp_zs_format(depth, stencil));
         ++plans;
      }
   }
   for (unsigned s = 0; s < COUNT(sizes); s++) {
      for (unsigned l = 0; l < COUNT(sizes); l++) {
         for (unsigned p = 0; p < COUNT(pixels); p++) {
            const uint32_t layers = sizes[l], samples = sizes[s], pf = pixels[p];
            struct pectin_pass plan = pectin_pass_plan(65, 47, samples, layers, pf, pf);
            plans++;
            assert(plan.samples == (samples == 4 ? 4 : 1) && plan.layers == (layers > 1 ? layers : 1));
            assert(plan.has_depth == (pf && pf != 253) && plan.has_stencil == !!pf && plan.zs_on == !!pf);
            assert(plan.zs_format == rp_zs_format(pf, pf));
            unsigned status = samples > 1 && samples != 4 ? PECTIN_PASS_SAMPLES :
                              layers > MF_MAX_LAYERS ? PECTIN_PASS_LAYERS :
                              layers > 1 && samples == 4 ? PECTIN_PASS_MULTISAMPLE_ARRAY : PECTIN_PASS_READY;
            assert(plan.status == status);
            if (status != PECTIN_PASS_READY)
               continue;
            for (unsigned mode = 0; mode < 28; mode++) {
               struct mfrp_attachment a = {
                  .pixel_format = pf, .handle = 2, .va = 0x10000, .offset = 128,
                  .width = 65, .height = 47, .pitch = 2048, .layer_stride = 131072,
                  .load = mode % 4, .store = 1, .resolve = mode & 1, .resolve_va = 0x20000,
                  .resolve_handle = mode < 2 ? 0 : 3, .resolve_pitch = 1024,
               };
               switch (mode) {
               case 2: a.handle = 0; break;
               case 3: a.va = 0; break;
               case 4: a.width--; break;
               case 5: a.height--; break;
               case 6: a.offset++; break;
               case 7: a.offset = 16; break;
               case 8: a.pitch = 64; break;
               case 9: a.pitch--; break;
               case 10: a.pitch += 64; break;
               case 11: a.layer_stride = 16; break;
               case 12: a.layer_stride++; break;
               case 13: a.va = UINT32_MAX; break;
               case 14: a.resolve_va = 0; break;
               case 15: a.resolve_pitch++; break;
               case 16: a.resolve_offset++; break;
               case 17: a.resolve_pitch = 16; break;
               case 18: a.store = 0; break;
               case 19: a.height = UINT32_MAX; break;
               case 20: a.width = UINT32_MAX; break;
               case 21: a.pitch = UINT32_MAX - 127; break;
               case 22: a.offset = UINT32_MAX - 63; break;
               case 23: a.va = UINT32_MAX - (a.offset + a.pitch * a.height - 1); break;
               case 24: a.pitch = reference_zs_pitch(a.width, a.height); break;
               case 25: a.pitch = reference_s8_pitch(a.width, a.height); break;
               }
               check_attachment(plan, a, mode == 26 ? 7 : 0);
            }
         }
      }
   }
}

/* Preserve the creation order at 2114b54, including the last occupied
 * color slot, a resolve held for a late store and one pool retry. */
enum { ALLOCATE_PASS = 4, ACQUIRE_POOL, RETIRE_PASS, START_JOB };
struct creation {
   uint8_t events[12];
   unsigned count, fail, attempts;
   bool all_load;
};

static bool
creation_event(struct creation *c, uint8_t event)
{
   assert(c->count < COUNT(c->events));
   c->events[c->count++] = event;
   return c->count != c->fail;
}

static bool
allocate_pass(void *data, const struct pectin_pass *plan)
{
   assert(plan->samples == 4 && plan->layers == 1 && plan->has_depth && plan->has_stencil);
   return creation_event(data, ALLOCATE_PASS);
}

static bool
bind_surface(void *data, uint8_t kind, uint32_t index, const struct mfrp_attachment *a,
             const struct pectin_pass_target *target)
{
   assert(target->status == PECTIN_PASS_READY);
   switch (kind) {
   case RP_BEGIN_COLOR: assert((index == 1 || index == 7) && a->handle == index); break;
   case RP_BEGIN_RESOLVE: assert(index == 1 && a->resolve_handle == 9 && !target->store); break;
   case RP_BEGIN_DEPTH: assert(!index && a->pixel_format == 252); break;
   case RP_BEGIN_STENCIL: assert(index == 1 && a->pixel_format == 253); break;
   default: assert(false);
   }
   return creation_event(data, kind);
}

static bool
acquire_pool(void *data, uint32_t nrt)
{
   struct creation *c = data;
   assert(nrt == 8);
   creation_event(c, ACQUIRE_POOL);
   return ++c->attempts == 2;
}

static bool retire_pass(void *data) { return creation_event(data, RETIRE_PASS); }

static bool
start_job(void *data, bool all_load)
{
   struct creation *c = data;
   c->all_load = all_load;
   return creation_event(c, START_JOB);
}

static void
check_creation(void)
{
   const uint8_t order[] = {
      ALLOCATE_PASS, RP_BEGIN_COLOR, RP_BEGIN_RESOLVE, RP_BEGIN_COLOR, ACQUIRE_POOL, RETIRE_PASS,
      ACQUIRE_POOL, RP_BEGIN_DEPTH, RP_BEGIN_STENCIL, START_JOB,
   };
   struct mfrp_pass_desc d = {.width = 16, .height = 16, .samples = 4};
   d.color[1] = d.color[7] = d.depth = d.stencil = (struct mfrp_attachment){
      .width = 16, .height = 16, .pitch = 128, .pixel_format = 70, .handle = 1, .va = 4096, .load = 1,
   };
   d.color[7].handle = 7;
   d.color[1].resolve_handle = 9;
   d.color[1].resolve_va = 8192;
   d.color[1].resolve_pitch = 64;
   d.depth.pixel_format = 252;
   d.stencil.pixel_format = 253;
   for (unsigned load = 0; load <= 2; ++load) {
      d.color[7].load = load;
      for (unsigned fail = 0; fail <= COUNT(order); ++fail) {
         if (fail && order[fail - 1] == ACQUIRE_POOL) continue;
         struct creation c = {.fail = fail};
         const struct pectin_pass_diagnostic error = pectin_test_begin_pass(
            &formats, &d, &c, allocate_pass, bind_surface, acquire_pool, retire_pass, start_job);
         assert(c.count == (fail ? fail : COUNT(order)) && !memcmp(c.events, order, c.count));
         if (!fail)
            assert(!error.text[0] && c.all_load == (load == 1));
         else if (order[fail - 1] == RETIRE_PASS)
            assert(!strcmp(error.text, "too many render passes in flight"));
         else if (order[fail - 1] == START_JOB)
            assert(!strcmp(error.text, "render job set-up failed (16x16, 8 targets)"));
         else
            assert(!strcmp(error.text, "out of memory"));
      }
   }
   d.color[1].resolve = 1;
   d.color[1].resolve_handle = 0;
   struct creation c = {0};
   struct pectin_pass_diagnostic error = pectin_test_begin_pass(
      &formats, &d, &c, allocate_pass, bind_surface, acquire_pool, retire_pass, start_job);
   assert(c.count == 2 && !memcmp(c.events, order, c.count));
   assert(!strcmp(error.text, "colour attachment 1: multisample resolve without a resolve texture"));
}

static void
check_images(void)
{
   for (unsigned w = 0; w < COUNT(sizes); w++) {
      for (unsigned h = 0; h < COUNT(sizes); h++) {
         uint32_t width = sizes[w], height = sizes[h];
         assert(pectin_test_pass_pitch(&formats, width, height, true) == reference_zs_pitch(width, height));
         assert(pectin_test_pass_pitch(&formats, width, height, false) == reference_s8_pitch(width, height));
         for (unsigned i = 0; i < 4; i++) {
            uint32_t f = i & 1 ? 2 : 1, layers = i == 2 ? 256 : 1;
            enum mf_format fmt = i < 2 ? MF_FORMAT_S8 : MF_FORMAT_D32F;
            struct pectin_pass_target t = pectin_pass_scratch(&formats, width, height, f * f, layers, fmt);
            uint32_t size = (mf_surface_uif_size_fmt(width * f, height * f, fmt) + 4095u) & ~4095u;
            assert(t.format == fmt && t.width == width * f && t.height == height * f);
            assert(t.layer_stride == (layers > 1 ? size : 0));
            assert(t.bytes == (!size || layers > UINT32_MAX / size ? 0 : size * layers));
         }
      }
   }
}

static void
check_textures(void)
{
   for (unsigned k = 0; k < 8; k++) {
      for (unsigned l = 0; l <= MFCS_MAX_LEVELS + 1; l++) {
         for (unsigned flags = 0; flags < 32; flags++) {
            struct mfcs_texture t = {
               .kind = k, .handle = 1, .offset = 4096, .levels = l, .layers = flags & 4 ? 17 : 1,
               .height = flags & 8 ? UINT32_MAX : 47, .pitch = flags & 16 ? UINT32_MAX : 640,
               .pixel_format = flags & 1 ? 260 : 253, .owned_bo = flags & 2,
            };
            for (unsigned i = 0; i < MFCS_MAX_LEVELS; i++) {
               t.level_offset[i] = i == 3 ? 0 : t.offset + 4096 * i;
               t.level_pitch[i] = 512 - 13 * i;
            }
            for (int plane = 0; plane < 3; plane++) {
               struct mfcs_texture tex, ref;
               memcpy(&tex, &t, sizeof(t));
               memcpy(&ref, &t, sizeof(t));
               if (!plane) {
                  mfcs_bind_depth_plane(&tex);
                  reference_bind_depth_plane(&ref);
               } else {
                  mfcs_bind_stencil_plane(&tex, plane - 1);
                  reference_bind_stencil_plane(&ref, plane - 1);
               }
               assert(!memcmp(&tex, &ref, sizeof(ref)));
               for (unsigned side = 1; side <= 12; side++)
                  assert(pectin_test_texture_span(&tex, side) == reference_span(&ref, side));
               textures++;
            }
         }
      }
   }
}

static void
check_counters(void)
{
   for (uint32_t i = 0; i < 32768; ++i) {
      const uint32_t off = i * 8, local = i % 1024;
      struct pectin_counter c = pectin_pass_counter(off, off + 8);
      assert(c.buffer == i / 1024 && c.offset == local / 16 * 1024 + local % 16 * 4);
      assert(pectin_pass_counter(off, off + 7).buffer == UINT32_MAX);
      assert(pectin_pass_counter(off + 1, SIZE_MAX).buffer == UINT32_MAX);
   }
   assert(pectin_pass_counter(32768 * 8, SIZE_MAX).buffer == UINT32_MAX);
   assert(pectin_pass_counter(UINT32_MAX - 7, SIZE_MAX).buffer == UINT32_MAX);
   uint8_t modes[1024], gpu[65536] = {0}, results[8194], expected[8194];
   for (unsigned add = 0; add <= 1; ++add) {
      memset(results, 0xff, sizeof(results));
      memcpy(expected, results, sizeof(results));
      for (unsigned i = 0; i < 1024; ++i) {
         modes[i] = i % 3;
         uint32_t count = i % 5 ? i * 7 : 0;
         memcpy(gpu + i / 16 * 1024 + i % 16 * 4, &count, sizeof(count));
         if (!modes[i])
            continue;
         uint64_t value = add ? UINT64_MAX : 0;
         if (modes[i] == 1)
            value |= count != 0;
         else
            value += count;
         memcpy(expected + 1 + 8 * i, &value, 8);
      }
      pectin_pass_visibility(modes, gpu, results + 1, add);
      assert(!memcmp(results, expected, sizeof(results)));
   }
}

/* Original pool scan and wrapper rules in mfcs.c at 6396074. */
static unsigned
reference_pick(struct pectin_pools p, bool compact, unsigned limit)
{
   unsigned empty = UINT32_MAX, idle = UINT32_MAX, pools = 0;
   for (unsigned i = 0; i < 16; ++i) {
      unsigned bit = 1u << i;
      pools += !!(p.allocated & bit);
      if (p.busy & bit)
         continue;
      if (!(p.allocated & bit)) {
         if (empty == UINT32_MAX)
            empty = i;
      } else if (!!(p.compact & bit) == compact) {
         return i;
      } else {
         idle = i;
      }
   }
   return empty != UINT32_MAX && (idle == UINT32_MAX || pools <= limit) ? empty : idle;
}

static void
check_resources(void)
{
   for (uint32_t mask = 0; mask <= UINT16_MAX; ++mask) {
      for (unsigned variant = 0; variant < 4; ++variant) {
         const struct pectin_pools p = {
            mask, variant & 1 ? mask * 313u : 0, variant & 2 ? mask & (mask * 11u) : 0,
         };
         for (unsigned compact = 0; compact < 2; ++compact)
            for (unsigned limit = 3; limit <= 15; limit += 12)
               assert(pectin_pick_pool(p, compact, limit) == reference_pick(p, compact, limit));
      }
   }
   const uint32_t sizes[] = {0, 1, 17, 4096, UINT32_MAX};
   for (unsigned bits = 0; bits < 4096; ++bits) {
      struct mf_bo bo[3] = {
         {.handle = 4, .offset = 8, .shared_read = true, .size = UINT32_MAX},
         {.handle = 4, .offset = 16, .surface_id = 7, .shared_read = bits & 1, .size = 17},
         {.handle = 6, .offset = 16, .surface_id = 9, .size = 4096},
      };
      for (unsigned i = 0; i < 3; ++i) {
         bo[i].no_sync = bits & 2;
         bo[i].no_post_sync = bits & 4;
      }
      struct pectin_access a = {4 + ((bits >> 3) & 3), ((bits >> 5) & 3) * 8,
                                bits & 128 ? (bits & 256 ? 7 : 9) : 0, bits & 512};
      const unsigned n = bits % 4;
      const bool no_sync = bits & 1024, no_post = bits & 2048;
      const unsigned size = sizes[bits % 5];
      bool conflict = false;
      unsigned index = UINT32_MAX;
      struct mf_bo expected[3];
      memcpy(expected, bo, sizeof(bo));
      for (unsigned i = 0; i < n; ++i) {
         struct mf_bo *b = &expected[i];
         if (b->handle != a.handle && !(a.surface_id && a.surface_id == b->surface_id))
            continue;
         if (!(!a.surface_id && a.shared_read && b->shared_read && a.offset && b->offset == a.offset))
            conflict = true;
         if (b->handle != a.handle || b->offset != a.offset)
            continue;
         index = i;
         b->shared_read &= a.shared_read;
         b->no_sync &= no_sync;
         b->no_post_sync &= no_post;
         if (size && size != UINT32_MAX && (b->size == UINT32_MAX || size > b->size))
            b->size = size;
      }
      assert(pectin_conflicts(a, bo, n) == conflict);
      assert(pectin_merge_binding(a, bo, n, size, no_sync, no_post) == index);
      assert(!memcmp(bo, expected, sizeof(bo)));
   }
}

/* Retirement order in mfcs.c at 212bf17. A copy error never skips waiting
 * for the render, and a missing shared receipt forces just one submission. */
struct retirement {
   uint64_t receipt, published, sequence, mark, failure;
   uint32_t fault;
   bool copied, rendered;
   unsigned count;
   uint8_t steps[12];
};

static uint64_t
retire_step(void *context, uint8_t step, uint64_t value)
{
   struct retirement *r = context;
   assert(r->count < COUNT(r->steps));
   r->steps[r->count++] = step;
   switch (step) {
   case RP_RETIRE_COPIES: return r->copied;
   case RP_RETIRE_RECEIPT: return r->receipt;
   case RP_RETIRE_SUBMIT: r->receipt = r->published; break;
   case RP_RETIRE_RENDER: r->sequence = value; return r->rendered;
   case RP_RETIRE_MARK: r->mark = value; break;
   case RP_RETIRE_READ_FAULT: return r->fault;
   case RP_RETIRE_FAIL: r->failure = value; break;
   }
   return 0;
}

static void
check_retirement(void)
{
   const uint64_t receipts[] = {0, 1, UINT64_MAX - 1, MF_PART_FAILED};
   unsigned traces = 0;
   for (unsigned i = 0; i < COUNT(receipts); ++i)
      for (unsigned j = 0; j < COUNT(receipts); ++j)
         for (unsigned flags = 0; flags < 16; ++flags) {
            struct retirement r = {
               .receipt = receipts[i], .published = receipts[j], .copied = flags & 1,
               .rendered = flags & 2, .fault = flags >> 2,
            };
            const uint64_t receipt = r.receipt ? r.receipt : r.published;
            const bool accepted = receipt && receipt != MF_PART_FAILED;
            const bool ok = accepted && r.copied && r.rendered;
            uint8_t steps[12] = {RP_RETIRE_CLEAR_FAULT, RP_RETIRE_COPIES, RP_RETIRE_RECEIPT};
            unsigned n = 3;
            if (!r.receipt) {
               steps[n++] = RP_RETIRE_SUBMIT;
               steps[n++] = RP_RETIRE_RECEIPT;
            }
            if (accepted) steps[n++] = RP_RETIRE_RENDER;
            steps[n++] = RP_RETIRE_MARK;
            if (!ok) {
               steps[n++] = RP_RETIRE_INVALIDATE;
               steps[n++] = RP_RETIRE_READ_FAULT;
               steps[n++] = RP_RETIRE_FAIL;
            }
            steps[n++] = RP_RETIRE_DEQUEUE;
            const uint64_t resolved = pectin_retire_pass(&r, retire_step);
            assert(resolved == (receipt ? receipt : MF_PART_FAILED));
            assert(n == r.count && !memcmp(r.steps, steps, n));
            assert(r.mark == ok && r.sequence == (accepted ? receipt : 0));
            assert(r.failure == (ok ? 0 : r.fault ? r.fault : 4));
            ++traces;
         }
   printf("Matched %u retirement traces and shared receipt queries\n", traces);
}

static struct mf_bo pending[RP_MAX_POOLS - 1];
static unsigned events[64], nevents;

static void
record_event(unsigned event)
{
   assert(nevents < COUNT(events));
   events[nevents++] = event;
}

static uint32_t
pending_output(uint32_t index)
{
   record_event(100 + index);
   return index % 4 == 0 ? 9 : 0;
}

static bool
pending_conflict(uint32_t index, struct pectin_access access)
{
   record_event(200 + index);
   return pectin_conflicts(access, &pending[index], 1);
}

static void
retire_oldest(void)
{
   record_event(300);
}

static void
check_waits(void)
{
   unsigned cases = 0;
   for (unsigned i = 0; i < COUNT(pending); ++i)
      pending[i] = (struct mf_bo){
         .handle = 1 + i % 4, .offset = 64, .shared_read = i & 4, .surface_id = i % 3 ? 0 : 8,
      };
   for (unsigned n = 0; n <= COUNT(pending); ++n)
      for (unsigned bits = 0; bits < 128; ++bits) {
         const uint32_t handle = bits & 7, sid = bits & 8 ? 8 + ((bits >> 4) & 1) : 0;
         const struct pectin_access access = {handle, bits & 32 ? 64 : 0, sid, bits & 64};
         nevents = 0;
         if (handle || sid) {
            for (unsigned i = n; i; --i) {
               if ((sid && sid == pending_output(i - 1)) || pending_conflict(i - 1, access)) {
                  while (i--) retire_oldest();
                  break;
               }
            }
         }
         unsigned expected[COUNT(events)], count = nevents;
         memcpy(expected, events, sizeof(expected));
         nevents = 0;
         pectin_wait_storage(access, n, pending_output, pending_conflict, retire_oldest);
         assert(nevents == count && !memcmp(events, expected, count * sizeof(*events)));

         unsigned first = 0;
         while (first < n && pending[first].handle != handle) ++first;
         nevents = 0;
         assert(pectin_resource_idle(handle, n, pending_conflict) == (first == n));
         assert(nevents == (handle ? first + (first < n) : 0));
         for (unsigned i = 0; i < nevents; ++i) assert(events[i] == 200 + i);
         ++cases;
      }
   printf("Matched %u storage waits and idle queries\n", cases);
}

static bool
wait_copy(uint64_t sequence)
{
   record_event(sequence);
   return sequence != 2 && sequence != 5;
}

static void
invalidate_copy(uint32_t handle, uint32_t sid)
{
   assert(handle == 17 && !sid);
   record_event(100);
}

static void
wait_storage(struct pectin_access access)
{
   assert(access.offset == 64 && access.shared_read && access.surface_id == 12);
   record_event(access.handle);
}

static bool
wait_writer(uint32_t handle)
{
   record_event(handle + 100);
   return handle != 4;
}

static void
check_copy_and_input_waits(void)
{
   uint64_t receipts[MFCS_MAX_LEVELS] = {1, 2, 0, 4, 5, 6, 7};
   const unsigned copies[] = {1, 2, 100, 4, 5, 100, 6};
   nevents = 0;
   assert(!pectin_complete_copies(receipts, 6, 17, wait_copy, invalidate_copy));
   assert(nevents == COUNT(copies) && !memcmp(events, copies, sizeof(copies)));
   for (unsigned i = 0; i < 6; ++i) assert(!receipts[i]);
   assert(receipts[6] == 7);
   assert(pectin_complete_copies(receipts, 6, 17, wait_copy, invalidate_copy));
   assert(nevents == COUNT(copies));

   struct mf_bo inputs[5];
   for (unsigned i = 0; i < COUNT(inputs); ++i)
      inputs[i] = (struct mf_bo){
         .handle = i + 1, .offset = 64, .shared_read = true, .surface_id = 12,
         .no_sync = i & 1, .binning = i & 2,
      };
   const unsigned waits[] = {1, 3, 103, 4, 104};
   nevents = 0;
   struct pectin_input_wait plan[COUNT(inputs)];
   const uint32_t count = pectin_input_waits(inputs, COUNT(inputs), plan);
   bool ok = true;
   for (uint32_t i = 0; i < count && ok; ++i) {
      wait_storage(plan[i].access);
      if (plan[i].writer) ok = wait_writer(plan[i].access.handle);
   }
   assert(!ok);
   assert(nevents == COUNT(waits) && !memcmp(events, waits, sizeof(waits)));
}

struct submission_trace {
   unsigned flags, count;
   uint8_t steps[12]; /* full split including mirror preparation */
};

static bool
record_step(void *data, uint8_t step)
{
   struct submission_trace *trace = data;
   assert(trace->count < sizeof(trace->steps));
   trace->steps[trace->count++] = step;
   return (trace->flags & (1u << step)) != 0;
}

/* Preserve the native short circuits, including checking copies after a failed synchronous submission. */
static bool
reference_submit(bool share, struct submission_trace *trace)
{
   if (share) {
      if (!record_step(trace, RP_CAN_QUEUE) || !record_step(trace, RP_WAIT_INPUTS))
         return false;
      record_step(trace, RP_MAKE_ROOM);
      if (!record_step(trace, RP_JOIN))
         return false;
      record_step(trace, RP_MARK);
      record_step(trace, RP_TRACK_SHARED);
      return true;
   }
   record_step(trace, RP_FLUSH_EARLIER);
   if (!record_step(trace, RP_WAIT_INPUTS))
      return false;
   record_step(trace, RP_MARK);
   if (record_step(trace, RP_CAN_QUEUE)) {
      record_step(trace, RP_MAKE_ROOM);
      if (!record_step(trace, RP_SUBMIT_ASYNC)) {
         record_step(trace, RP_INVALIDATE);
         return false;
      }
      return true;
   }
   bool ok = record_step(trace, RP_SUBMIT_SYNC);
   ok &= record_step(trace, RP_FINISH_COPIES);
   record_step(trace, ok ? RP_MARK : RP_INVALIDATE);
   return ok;
}

/* The native split stops at the first failure. Final jobs still report a
 * failed encoding, submission or visibility readback to the timing hooks. */
static bool
reference_split(bool prepare, struct submission_trace *trace)
{
   if (!record_step(trace, RP_PRESERVE_TARGETS))
      return false;
   if (prepare) {
      record_step(trace, RP_DRAIN);
      record_step(trace, RP_PREPARE_MIRRORS);
   }
   if (!record_step(trace, RP_COPY_SHADOWS))
      return false;
   if (!record_step(trace, RP_ENCODE))
      return false;
   if (!record_step(trace, RP_SUBMIT))
      return false;
   record_step(trace, RP_RECORD_SPLIT);
   record_step(trace, RP_INVALIDATE_COLORS);
   record_step(trace, RP_INVALIDATE_DEPTH_STENCIL);
   record_step(trace, RP_RELEASE_SHADOWS);
   return record_step(trace, RP_RESTART);
}

static bool
reference_finish(bool mip, struct submission_trace *trace)
{
   if (!record_step(trace, RP_COPY_SHADOWS))
      return false;
   bool ok = true;
   const bool shared = !mip && record_step(trace, RP_TRY_SHARE);
   if (!shared && !record_step(trace, RP_ENCODE))
      ok = false;
   else if (!shared && !record_step(trace, RP_SUBMIT))
      ok = false;
   else if (!record_step(trace, RP_VISIBILITY))
      ok = false;
   else {
      record_step(trace, RP_INVALIDATE_DEPTH_STENCIL);
      record_step(trace, RP_PUBLISH_TIME);
      record_step(trace, RP_CACHE_COLORS);
   }
   record_step(trace, ok ? RP_RECORD_FINAL : RP_RECORD_FAILURE);
   return ok;
}

static void
check_completion(void)
{
   const uint8_t split[] = {RP_PRESERVE_TARGETS, RP_COPY_SHADOWS, RP_ENCODE, RP_SUBMIT, RP_RESTART};
   const uint8_t finish[] = {RP_COPY_SHADOWS, RP_TRY_SHARE, RP_ENCODE, RP_SUBMIT, RP_VISIBILITY};
   for (unsigned mask = 0; mask < 32; ++mask) {
      struct submission_trace intermediate = {0}, final = {0};
      for (unsigned i = 0; i < COUNT(split); ++i) {
         if (mask & (1u << i)) {
            intermediate.flags |= 1u << split[i];
            final.flags |= 1u << finish[i];
         }
      }
      for (unsigned enabled = 0; enabled <= 1; ++enabled) {
         struct submission_trace a = intermediate, b = a;
         assert(reference_split(enabled, &a) == pectin_split_pass(enabled, &b, record_step));
         assert(a.count == b.count && !memcmp(a.steps, b.steps, a.count));
         a = b = intermediate;
         assert(pectin_pass_barrier(true, 1, enabled, &b, record_step) == RP_BARRIER_FAILED);
         assert(pectin_pass_barrier(false, 0, enabled, &b, record_step) == RP_BARRIER_EMPTY);
         assert(!b.count);
         const uint8_t expected = reference_split(enabled, &a) ? RP_BARRIER_SPLIT : RP_BARRIER_REJECTED;
         assert(pectin_pass_barrier(false, 1, enabled, &b, record_step) == expected);
         assert(a.count == b.count && !memcmp(a.steps, b.steps, a.count));
         a = b = final;
         assert(reference_finish(enabled, &a) == pectin_finish_pass(enabled, &b, record_step));
         assert(a.count == b.count && !memcmp(a.steps, b.steps, a.count));
      }
   }
   puts("Matched 64 split and 64 final job traces");
}

static void
check_store_actions(void)
{
   for (unsigned mask = 0; mask < 8; ++mask) {
      const bool bound = mask & 1, requested = mask & 2, available = mask & 4;
      assert(pectin_aspect_store(requested, bound, available) == !(requested && (!bound || available)));
      const struct pectin_pass_diagnostic d = pectin_color_store(UINT32_MAX, bound, requested, available);
      const char *message = !bound ? "store action for colour attachment 4294967295, which the pass does not have" :
         requested && !available ? "colour attachment 4294967295: multisample resolve without a resolve texture" : "";
      assert(!strcmp(d.text, message));
   }
}

static void
check_split(void)
{
   const struct pectin_pass_job defaults = {.targets = 1};
   assert(pectin_compact_job(defaults, false, false));
   assert(!pectin_compact_job(defaults, false, true));
   assert(pectin_compact_job(defaults, true, true));
   for (unsigned layers = 0; layers <= 256; ++layers)
      for (unsigned flags = 0; flags < 4; ++flags)
         for (unsigned buffers = 61; buffers <= 65; ++buffers)
            for (unsigned shadows = 31; shadows <= 33; ++shadows) {
               struct pectin_capacity c = {buffers, shadows, flags & 1, flags & 2};
               struct pectin_pass_room room = pectin_pass_draw_room(c, layers);
               const unsigned budget = MF_MAX_JOB_BOS - c.transient_depth - c.transient_stencil;
               assert(room.resources_full == (buffers > budget || shadows > 32));
               assert(room.indirect == 64 * 1024 + (layers > 1 ? layers * 256u : 0u));
            }
   for (unsigned flags = 0; flags < 32; ++flags) {
      const unsigned store = flags & 3, scratch = (flags >> 2) & 3;
      const bool same = flags & 16, depth = flags & 1, stencil = flags & 2;
      unsigned invalidate = 0;
      for (unsigned i = 0; i < 2; ++i)
         if ((store & (1u << i)) && !(scratch & (1u << i)) && (!i || !(store & 1) || !same))
            invalidate |= 1u << i;
      assert(pectin_invalidate_aspects(store, scratch, same) == invalidate);
      assert(pectin_split_aspects(depth, stencil, same) == depth + 2 * (stencil && !(depth && same)));
   }
}

/* WindowServer bounds from mfcs.c at 4303980. Include partial and full
 * scissors, unsupported indices and the edges of both draw limits. */
static void
check_bounds(void)
{
   const uint32_t edges[] = {0, 1, 15, 16, 17, UINT32_MAX};
   unsigned clips = 0, shapes = 0;
   for (unsigned i = 0; i < 1296; ++i) {
      unsigned x = edges[i % 6], y = edges[i / 6 % 6], right = edges[i / 36 % 6], bottom = edges[i / 216];
      bool clip = x < right && y < bottom && right <= 16 && bottom <= 16 &&
                  (x || y || right < 16 || bottom < 16);
      assert(pectin_partial_clip(16, 16, x, y, right, bottom) == clip);
      ++clips;
   }
   const uint32_t counts[] = {0, 2, 3, 4, 192, 193};
   for (unsigned flags = 0; flags < 256; ++flags) {
      for (unsigned primitive = 0; primitive < 6; ++primitive) {
         for (unsigned i = 0; i < sizeof(counts) / sizeof(counts[0]); ++i) {
            const struct pectin_bound_draw d = {
               .viewport = {flags & 1, flags & 2, 640 + (flags & 4), 480 + (flags & 8)},
               .width = 640, .height = 480, .vertices = counts[i], .stride = 48 + (flags & 16),
               .instances = 1 + (flags & 32), .primitive = primitive,
               .index_type = flags & 64 ? 2 : i % 2, .offset = flags & 128,
            };
            bool fixed = !flags && (primitive == 3 || primitive == 4) && counts[i] >= 3 && counts[i] <= 192;
            assert(pectin_fixed_draw(d) == fixed);
            ++shapes;
         }
      }
   }
   printf("Matched %u scissor and %u fixed-position draw decisions\n", clips, shapes);
}

static void
check_submission(void)
{
   check_bounds();
   for (unsigned i = 0; i < 4096; ++i) {
      struct submission_trace a = {.flags = i >> 1}, b = a;
      const bool before = reference_submit(i & 1, &a);
      assert(pectin_submit_pass(i & 1, &b, record_step) == before);
      assert(a.count == b.count && !memcmp(a.steps, b.steps, a.count));
   }
   for (unsigned mask = 0; mask < 65536; mask++) {
      const struct pectin_pass_store s = {
         .job = {1 + (mask & 1), 1 + (mask & 2), 1 + (mask & 4), 1 + (mask & 8), mask & 16},
         .handle = 7, .offset = mask & 32, .stride = 256, .width = 64 + (mask & 1024), .height = 48 + (mask & 2048),
         .pass_width = 64 + (mask & 64), .pass_height = 48 + (mask & 128),
         .output_handle = 7 + (mask & 256), .output_pitch = 256 + (mask & 512),
         .output_width = 64, .output_height = 48,
         .store = !(mask & 4096), .load = !(mask & 8192), .resolve = mask & 16384, .raster = !(mask & 32768),
      };
      assert(pectin_partial_store(s) == !mask);
      const bool server = mask & 32, disabled = mask & 64;
      assert(pectin_compact_job(s.job, server, disabled) == (server || (!disabled && !(mask & 23))));
      const bool root = mask & 256, failed = mask & 512;
      assert(pectin_keep_mip(s.job, root, failed, s.resolve) == (root && !failed && !(mask & 31) && !s.resolve));
      const unsigned draws = (mask >> 5) & 127;
      assert(pectin_can_bound(s.job, draws, 8192 + !!(mask & 4096), 8192 + !!(mask & 8192), !(mask & 16384)) ==
             (!(mask & (31 | 4096 | 8192 | 16384)) && draws && draws <= 64));
      const bool queued = mask & 32, marked = mask & 64;
      const unsigned sid = mask & 128, target = mask & 512 ? sid : 0;
      const bool tracked = !marked || (sid && sid == target && s.handle == s.output_handle);
      assert(pectin_job_can_queue(s.job, queued, marked, sid, s.output_handle, target, s.handle) ==
             (queued && tracked && !(mask & 31)));
   }
   puts("Matched 4096 submission traces and 65536 queue and damage records");
}

static void
check_params(void)
{
   const uint32_t formats[] = {70, 115, 253, 543};
   const uint32_t grid[] = {11, 32, 7};
   struct mfcs_texture inputs[32];
   for (unsigned trial = 0; trial < 4096; ++trial) {
      for (unsigned i = 0; i < 32; ++i) {
         struct mfcs_texture *t = &inputs[i];
         *t = (struct mfcs_texture){
            .handle = (trial + i) % 5, .width = sizes[(trial + i) % COUNT(sizes)], .height = i * 31,
            .layers = (trial + i) % 6, .levels = (trial + i) % 18, .pitch = 64 * i, .offset = 512,
            .pixel_format = formats[(trial + i) % COUNT(formats)],
         };
         for (unsigned l = 1; l < MFCS_MAX_LEVELS; ++l) {
            t->level_offset[l] = 128 * l + i;
            t->level_pitch[l] = i + l * 32;
         }
      }
      const uint32_t mask = trial == 0 ? 0 : trial <= 32 ? 1u << (trial - 1) : trial * 2654435761u;
      uint32_t before[1128] = {0}, after[1128] = {0};
      reference_compute(before, grid, trial, 17, mask, inputs);
      pectin_test_compute_params(after, grid, trial, 17, mask, inputs, uif_param);
      assert(!memcmp(before, after, sizeof(before)));

      uint32_t original[2240] = {0}, port[2240] = {0};
      const int32_t base = (int32_t)trial - 2048;
      const uint32_t bytes = reference_render(original, base, mask, inputs, inputs + 16);
      assert(pectin_render_param_bytes(mask) == bytes && bytes <= sizeof(port));
      pectin_test_render_params(port, base, mask, inputs, inputs + 16, uif_param);
      assert(!memcmp(original, port, sizeof(original)));
   }
}

static void
check_binding_diagnostics(void)
{
   struct mfcs_texture unset;
   assert(!strcmp(pectin_binding_diagnostic(PECTIN_BIND_UNBOUND_SAMPLER, 15, 0, 0, false, &unset).text,
                  "sampler 15 is not bound"));
   assert(!strcmp(pectin_binding_diagnostic(PECTIN_BIND_UNBOUND_TEXTURE, 0, 0, 0, false, &unset).text,
                  "texture 0 is not bound or has no GPU memory"));
   struct mfcs_texture t = {
      .kind = 7, .swizzle = 0x7abc, .pixel_format = UINT32_MAX, .offset = 12, .pitch = 64,
      .level_offset[14] = 42, .level_pitch[14] = 27,
   };
   static const struct {
      uint8_t status;
      bool render;
      const char *message;
   } cases[] = {
      {PECTIN_BIND_UNSUPPORTED, true, "texture 2 pixel format 4294967295 is not supported"},
      {PECTIN_BIND_COMPRESSED, false, "texture 2 (compressed) cannot be written"},
      {PECTIN_BIND_SUBSAMPLED, false, "texture 2 pixel format 4294967295 (4:2:x) cannot be written"},
      {PECTIN_BIND_ALIGNMENT, true, "texture 2 is misaligned"},
      {PECTIN_BIND_ALIGNMENT, false, "texture 2 is misaligned (offset 12, pitch 64)"},
      {PECTIN_BIND_MIP, false, "texture 2 mip 14 is misaligned (offset 42, pitch 27)"},
      {PECTIN_BIND_KIND, true, "texture 2 is a cube array texture, the function takes a 2D multisample texture"},
      {PECTIN_BIND_KIND, false, "texture 2 is a cube array texture, the kernel takes a 2D multisample texture"},
      {PECTIN_BIND_SWIZZLE, true, "texture 2 swizzle 00007abc is not a MTLTextureSwizzleChannels"},
   };
   for (unsigned i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
      const struct pectin_pass_diagnostic d = pectin_binding_diagnostic(cases[i].status, 2, 6, 14, cases[i].render, &t);
      assert(!strcmp(d.text, cases[i].message));
   }
   t.kind = UINT8_MAX;
   assert(!strcmp(pectin_binding_diagnostic(PECTIN_BIND_KIND, 1, 0, 0, false, &t).text,
                  "texture 1 is a unknown texture, the kernel takes a 2D texture"));
}

int
main(void)
{
   check_binding_diagnostics();
   check_creation();
   check_params();
   check_split();
   check_store_actions();
   check_submission();
   check_completion();
   check_resources();
   check_retirement();
   check_waits();
   check_copy_and_input_waits();
   check_counters();
   check_attachments();
   check_images();
   check_textures();
   printf("Matched %u pass plans, %u target records, %u diagnostics and %u texture views\n",
          plans, targets, diagnostics, textures);
   return 0;
}
