/* Compare Metal state with mfcs.c using V3D's draw records and Mesa's
 * actual pipe_blendfactor and pipe_blend_func definitions. */
#define PECTIN_COMPILER_COMPARISON 1
#include "graphics/compiler/mfcs_render.h"
#include "graphics/compiler/air2nir.h"
#include "mesa_blend.h"
#include <assert.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "reference.inc"

static unsigned bindings, colors, primitives;

static int active_cpus, queries;

static int
read_cpus(void)
{
   queries++;
   return active_cpus;
}

struct vertex_trace {
   uint8_t steps[12];
   unsigned count;
   bool match, lender, ok;
};

static bool
vertex_step(void *context, uint8_t step)
{
   struct vertex_trace *trace = context;
   assert(trace->count < sizeof(trace->steps));
   trace->steps[trace->count++] = step;
   if (step == RP_VS_INPUTS_MATCH) return trace->match;
   if (step == RP_VS_FIND_LENDER) return trace->lender;
   return trace->ok;
}

/* Completion order from rp_compile_variant at dd1370e. */
static void
check_vertex_finish(void)
{
   for (unsigned flags = 0; flags < 128; flags++) {
      const bool started = flags & 1, vertex = flags & 2, fragment = flags & 4, coordinate = flags & 8;
      struct vertex_trace got = {.match = flags & 16, .lender = flags & 32, .ok = flags & 64};
      struct vertex_trace expected = got;
      const bool parallel = started && vertex && fragment && vertex_step(&expected, RP_VS_INPUTS_MATCH);
      if (started && !parallel) {
         vertex_step(&expected, RP_VS_DROP_VERTEX);
         if (fragment && vertex) vertex_step(&expected, RP_VS_REPORT_MISMATCH);
      }
      uint8_t result = RP_VS_FAILED;
      if (!fragment || !coordinate) {
         if (parallel) vertex_step(&expected, RP_VS_DROP_VERTEX);
         vertex_step(&expected, RP_VS_DROP_COORDINATE);
         vertex_step(&expected, RP_VS_FREE_SOURCE);
         if (fragment) vertex_step(&expected, RP_VS_DROP_PIPELINE);
      } else {
         bool lender = vertex_step(&expected, RP_VS_FIND_LENDER);
         vertex_step(&expected, RP_VS_START_TIMER);
         if (lender) {
            if (parallel) vertex_step(&expected, RP_VS_DROP_VERTEX);
            vertex_step(&expected, RP_VS_DROP_COORDINATE);
            vertex_step(&expected, RP_VS_FREE_SOURCE);
            if (vertex_step(&expected, RP_VS_BORROW)) result = RP_VS_BORROWED;
         } else if (parallel) {
            vertex_step(&expected, RP_VS_FREE_SOURCE);
            if (vertex_step(&expected, RP_VS_FINISH)) result = RP_VS_PARALLEL;
         } else if (vertex_step(&expected, RP_VS_COMPILE)) {
            result = RP_VS_SERIAL;
         }
      }
      assert(pectin_finish_vertex(started, vertex, fragment, coordinate, &got, vertex_step) == result);
      assert(got.count == expected.count && !memcmp(got.steps, expected.steps, got.count));
   }
}

/* Expected decisions from the locked branches in mfcs.c at 4b26902. */
static void
check_schedule(void)
{
   for (unsigned flags = 0; flags < 4; ++flags) {
      const bool destroyed = flags & 1, ok = flags & 2;
      for (unsigned x = RP_X_DONE; x <= RP_X_FAILED; ++x) {
         const bool queued = x == RP_X_QUEUED;
         const unsigned status = x == RP_X_DONE ? RP_READY : x == RP_X_FAILED ? RP_FAILED : RP_WAIT;
         assert(pectin_translation_action(x, RP_POLL, destroyed) == (x == RP_X_PENDING ? RP_QUEUE : status));
         assert(pectin_translation_action(x, RP_DRAW, destroyed) == (x == RP_X_PENDING || queued ? RP_RUN : status));
         assert(pectin_translation_action(x, RP_WORKER, destroyed) ==
                (queued ? (destroyed ? RP_RESET : RP_RUN) : RP_IGNORE));
         assert(pectin_translation_action(x, RP_CANCEL, destroyed) == (queued ? RP_RESET : RP_IGNORE));
         assert(pectin_translation_action(x, RP_ENQUEUE, destroyed) ==
                (x == RP_X_PENDING && !destroyed ? RP_QUEUE : RP_IGNORE));
      }
      for (unsigned v = RP_V_QUEUED; v <= RP_V_MISSING; ++v) {
         const unsigned poll = v == RP_V_MISSING ? RP_QUEUE : v != RP_V_DONE ? RP_WAIT : ok ? RP_READY : RP_FAILED;
         const unsigned take = v == RP_V_MISSING ? RP_CREATE : v == RP_V_QUEUED ? RP_RUN : RP_IGNORE;
         const unsigned draw = v == RP_V_COMPILING ? RP_WAIT : v == RP_V_DONE ? RP_READY : take;
         assert(pectin_variant_action(v, RP_POLL, ok, destroyed) == poll);
         assert(pectin_variant_action(v, RP_DRAW, ok, destroyed) == draw);
         assert(pectin_variant_action(v, RP_PREDICT, ok, destroyed) == take);
         assert(pectin_variant_action(v, RP_WORKER, ok, destroyed) ==
                (v == RP_V_QUEUED ? (destroyed ? RP_RELEASE : RP_RUN) : RP_IGNORE));
         assert(pectin_variant_action(v, RP_CANCEL, ok, destroyed) == (v == RP_V_QUEUED ? RP_FORGET : RP_IGNORE));
      }
   }
   for (int setting = -1; setting <= 17; ++setting)
      for (unsigned limit = 0; limit <= 16; ++limit)
         for (active_cpus = -1; active_cpus <= 8; ++active_cpus) {
            queries = 0;
            const bool override = setting >= 1 && setting <= 16;
            unsigned expected = active_cpus < 1 ? 2 : active_cpus > 4 ? 4 : active_cpus;
            if (override || limit)
               expected = override ? (unsigned)setting : limit;
            assert(pectin_compile_threads(setting, limit, read_cpus) == expected);
            assert(queries == (!override && !limit));
         }

   struct pectin_compile_queue queue = {0};
   for (unsigned n = 0; n <= 32; ++n) {
      for (unsigned popped = 0; popped <= n; ++popped) {
         struct rp_job jobs[33] = {0};
         for (unsigned i = 0; i < n; ++i)
            pectin_compile_push(&queue, &jobs[i]);
         for (unsigned i = 0; i < popped; ++i)
            assert(pectin_compile_pop(&queue) == &jobs[i]);
         assert(queue.tail == (popped < n ? &jobs[n - 1] : NULL));
         struct rp_job *detached = pectin_compile_drain(&queue);
         assert(!queue.head && !queue.tail);
         pectin_compile_push(&queue, &jobs[n]);
         for (unsigned i = popped; i < n; ++i) {
            assert(detached == &jobs[i]);
            detached = detached->next;
         }
         assert(!detached && pectin_compile_pop(&queue) == &jobs[n]);
         assert(!pectin_compile_pop(&queue));
      }
   }
   puts("Matched 180 compile decisions, 3230 thread limits and 561 queue drains");
}

/* Expected callback order from mfcs.c at b5613de. The scripts also check
 * where the pipeline lock is dropped and which steps may be skipped. */
struct compile_trace {
   uint8_t steps[8], replies[8];
   unsigned count, seen;
};

static void
expect_step(struct compile_trace *trace, uint8_t step, uint8_t reply)
{
   assert(trace->count < sizeof(trace->steps));
   trace->steps[trace->count] = step;
   trace->replies[trace->count++] = reply;
}

static uint8_t
compile_reply(void *context, uint8_t step)
{
   struct compile_trace *trace = context;
   assert(trace->seen < trace->count && trace->steps[trace->seen] == step);
   return trace->replies[trace->seen++];
}

static bool
compile_step(void *context, uint8_t step)
{
   return compile_reply(context, step);
}

static uint8_t
lookup_variant(void *context)
{
   return compile_reply(context, UINT8_MAX);
}

static void
check_translation_steps(void)
{
   for (unsigned flags = 0; flags < 8; ++flags) {
      const bool configured = flags & 1, translated = flags & 2, predicted = flags & 4;
      struct compile_trace trace = {0};
      expect_step(&trace, RP_TRANSLATE, translated);
      if (!translated)
         expect_step(&trace, RP_DISCARD_TEMPLATES, true);
      else if (!configured)
         expect_step(&trace, RP_FIND_FIELDS, true);
      expect_step(&trace, translated ? RP_PUBLISH_SUCCESS : RP_PUBLISH_FAILURE, true);
      if (translated && !configured) {
         expect_step(&trace, RP_PREDICT_KEY, predicted);
         if (predicted)
            expect_step(&trace, RP_COMPILE_PREDICTION, true);
      }
      pectin_run_translation(configured, &trace, compile_step);
      assert(trace.seen == trace.count);
   }

   for (unsigned state = RP_X_DONE; state <= RP_X_FAILED; ++state)
      for (unsigned ok = 0; ok <= 1; ++ok) {
         struct compile_trace trace = {0};
         const uint8_t final = ok ? RP_X_DONE : RP_X_FAILED;
         if (state == RP_X_PENDING || state == RP_X_QUEUED)
            expect_step(&trace, RP_RUN, final);
         if (state == RP_X_RUNNING) {
            expect_step(&trace, RP_WAIT, RP_X_RUNNING);
            expect_step(&trace, RP_WAIT, final);
         }
         const bool ready = state == RP_X_DONE || (state != RP_X_FAILED && ok);
         assert(pectin_ensure_translated(state, &trace, compile_reply) == ready);
         assert(trace.seen == trace.count);
      }
}

static void
check_variant_steps(void)
{
   const uint8_t requests[] = {RP_DRAW, RP_PREDICT, RP_WORKER};
   for (unsigned i = 0; i < sizeof(requests); ++i) {
      const bool draw = requests[i] == RP_DRAW, worker = requests[i] == RP_WORKER;
      for (unsigned state = RP_V_QUEUED; state <= RP_V_MISSING; ++state) {
         if (worker && state == RP_V_MISSING)
            continue;
         for (unsigned flags = 0; flags < 16; ++flags) {
            const bool destroyed = flags & 1, allocated = flags & 2, ok = flags & 4, wake = flags & 8;
            const bool released = worker && destroyed;
            const bool oom = state == RP_V_MISSING && !allocated;
            const bool compile = (state == RP_V_MISSING && allocated) || (state == RP_V_QUEUED && !released);
            struct compile_trace trace = {0};
            if (state == RP_V_MISSING)
               expect_step(&trace, RP_CREATE_VARIANT, allocated);
            if (state == RP_V_QUEUED)
               expect_step(&trace, released ? RP_RELEASE_VARIANT : RP_TAKE_VARIANT, true);
            if (compile) {
               expect_step(&trace, RP_UNLOCK_PIPELINE, true);
               expect_step(&trace, RP_COMPILE_VARIANT, true);
               if (draw)
                  expect_step(&trace, RP_RELOCK_PIPELINE, true);
            } else if (state == RP_V_COMPILING && draw) {
               expect_step(&trace, RP_BEGIN_WAIT, true);
               if (wake)
                  expect_step(&trace, RP_WAIT_VARIANT, false);
               expect_step(&trace, RP_WAIT_VARIANT, true);
               expect_step(&trace, RP_END_WAIT, true);
            }
            if (draw && !oom)
               expect_step(&trace, RP_CHECK_VARIANT, ok);
            if (draw || !compile)
               expect_step(&trace, RP_UNLOCK_PIPELINE, true);
            if (draw && oom)
               expect_step(&trace, RP_VARIANT_OOM, false);
            assert(pectin_schedule_variant(state, requests[i], destroyed, &trace, compile_step) == (draw && !oom && ok));
            assert(trace.seen == trace.count);
         }
      }
   }
}

static void
check_draw_poll(void)
{
   const uint8_t results[] = {RP_READY, RP_FAILED, RP_WAIT, RP_QUEUE};
   for (unsigned state = RP_X_DONE; state <= RP_X_FAILED; ++state)
      for (unsigned i = 0; i < sizeof(results); ++i)
         for (unsigned flags = 0; flags < 4; ++flags) {
            const bool missing = flags & 1, no_workers = flags & 2;
            struct compile_trace trace = {0};
            int ready = no_workers;
            if (state == RP_X_DONE)
               expect_step(&trace, UINT8_MAX, results[i]);
            if (state == RP_X_FAILED)
               ready = -1;
            else if (state == RP_X_DONE && results[i] != RP_QUEUE)
               ready = results[i] == RP_READY ? 1 : results[i] == RP_FAILED ? -1 : 0;
            else {
               if (state == RP_X_PENDING)
                  expect_step(&trace, RP_QUEUE_TRANSLATION, true);
               if (state == RP_X_DONE) {
                  expect_step(&trace, RP_STILL_MISSING, missing);
                  if (missing)
                     expect_step(&trace, RP_QUEUE_VARIANT, true);
               }
               expect_step(&trace, RP_NO_WORKERS, no_workers);
            }
            assert(pectin_draw_ready(state, &trace, lookup_variant, compile_step) == ready);
            assert(trace.seen == trace.count);
         }
}

static void
check_pipeline_keys(void)
{
   static char long_name[1051];
   memset(long_name, 'f', sizeof(long_name) - 1);
   const char *names[] = {NULL, "", "vertex", "\xff" "fragment", long_name};
   struct mfcs_constants table[2];
   struct mfrp_pipeline_desc d;
   for (unsigned round = 0; round < 512; ++round) {
      for (size_t i = 0; i < sizeof(d); ++i)
         ((uint8_t *)&d)[i] = (uint8_t)(round * 37 + i * 13);
      for (size_t i = 0; i < sizeof(table); ++i)
         ((uint8_t *)table)[i] = (uint8_t)(i * 31 + round);
      d.vs_name = names[round % 5];
      d.fs_name = names[round / 5 % 5];
      d.vs_bitcode = round & 1 ? table : NULL;
      d.fs_bitcode = round & 1 ? table + 1 : NULL;
      d.vs_linked = d.fs_linked = NULL;
      d.vs_constants = round & 2 ? table : NULL;
      d.fs_constants = (round < 256 || (round & 4)) ? table + 1 : NULL;
      if (round < 256) {
         memset(table[0].set, round & 8 ? 0 : 255, 16);
         table[1].set[0] = table[1].set[1] = 0;
         table[1].set[round / 64 % 2] = UINT64_C(1) << (round % 64);
      }
      for (unsigned disk = 0; disk < 2; disk++) {
         struct mfrp_pipeline_desc reference = d;
         if (disk)
            reference.vs_bitcode = reference.fs_bitcode = NULL;
         struct rp_keybuf old = {0};
         rp_share_key(&reference, &old);
         struct pectin_pipeline_key key = pectin_render_share_key(&d, disk);
         assert(!old.oom && key.b && key.cap == old.cap && key.n == old.n);
         assert(!memcmp(old.b, key.b, key.n));
         free(old.b);
         pectin_release_key(key);
      }
   }
   puts("Matched 512 pairs of local and disk pipeline keys and allocation capacities");
}

static void
check_specialization(void)
{
   struct reference_pipeline ref = {0}, got = {0};
   const uint64_t bases[] = { UINT64_MAX, 4095, 4096, 0, 0, 7, 11, 25, 128, 256 };
   const uint64_t buffers[] = { 31, UINT64_MAX, 30, 0, 1, 2 };
   for (unsigned b = 0; b < 6; b++)
      for (unsigned i = 0; i < 10; i++)
         for (unsigned bytes = 0; bytes <= 5; bytes++) {
            reference_record(&ref, buffers[b], bases[i], bytes, 4);
            pectin_render_record(got.field, &got.nfields, buffers[b], bases[i], bytes, 4);
            assert(got.nfields == ref.nfields && !memcmp(got.field, ref.field, sizeof(ref.field)));
         }
   assert(got.nfields == RP_MAX_FIELDS);
   uint32_t words[RP_MAX_FIELDS];
   const uint32_t inputs[] = {0, 1, 0x3c00, 0x3f800000, UINT32_MAX, 2, 0x80000000};
   for (unsigned round = 0; round < 16; round++) {
      uint8_t actual[32] = {0}, expected[32] = {0};
      if (round & 1)
         actual[0] = expected[0] = 0x55;
      for (unsigned i = 0; i < RP_MAX_FIELDS; i++)
         words[i] = round < 14 ? inputs[(i + round) % 7] : UINT32_MAX;
      assert(reference_pack(&ref, words, expected) == pectin_render_pack(got.field, got.nfields, words, actual));
      assert(!memcmp(actual, expected, sizeof(actual)));
      for (unsigned i = 0; i < RP_MAX_FIELDS; i++) {
         struct rp_field f = ref.field[i];
         assert(pectin_render_known(got.field, got.nfields, actual, f.buffer, f.offset, f.bytes) ==
                ((expected[i / 4] >> i % 4 * 2) & 3));
      }
      assert(pectin_render_known(got.field, got.nfields, actual, 0, 4096, 4) == RP_ANY);
   }
   for (unsigned i = 0; i < 512; i++) {
      uint8_t key[32] = {0};
      key[31] = i < 256 ? i % 13 : i / 8;
      assert(rp_want_values_locked(&ref, key) == pectin_render_want(got.wanted, &got.nvalue_variants, key));
      assert(got.nvalue_variants == ref.nvalue_variants && !memcmp(ref.wanted, got.wanted, sizeof(ref.wanted)));
   }
   assert(got.nvalue_variants == 16);
   puts("Matched 360 field discovery steps, 2048 fragment values and 512 variant requests");
}

struct vertex_calls {
   unsigned count;
   bool fail_upload;
   uint8_t buffers[5];
   uint32_t strides[5];
};

static bool
record_vertex(void *context, uint8_t buffer, uint8_t slot, uint32_t stride, bool upload)
{
   struct vertex_calls *calls = context;
   assert(slot == calls->count && slot < 5 && upload == (buffer & 1));
   calls->count++;
   calls->buffers[slot] = buffer;
   calls->strides[slot] = stride;
   return !upload || !calls->fail_upload;
}

static void
check_vertex_uploads(void)
{
   const uint8_t indices[MFRP_MAX_ATTRS] = {0, 0, 1, 2};
   struct mfrp_vertex_layout layouts[MFCS_MAX_BUFFERS] = {0};
   struct mfcs_buffer sources[MFCS_MAX_BUFFERS] = {
      [0] = {.handle = 42, .bytes = NULL, .bytes_len = 99},
      [1] = {.handle = 43, .bytes = indices, .bytes_len = sizeof(indices)},
   };
   struct vertex_calls calls = {0};
   struct pectin_vertex_slots draw = pectin_bind_vertices(3, indices, layouts, sources, &calls, record_vertex);
   assert(draw.status == RP_VERTEX_READY && draw.count == 3 && calls.count == 2);
   assert(draw.slots[0] == 0 && draw.slots[1] == 0 && draw.slots[2] == 1);
   calls = (struct vertex_calls){0};
   draw = pectin_bind_vertices(4, indices, layouts, sources, &calls, record_vertex);
   assert(draw.status == RP_VERTEX_UNBOUND && draw.buffer == 2 && draw.count == 3 && calls.count == 2);
   calls = (struct vertex_calls){.fail_upload = true};
   draw = pectin_bind_vertices(4, indices, layouts, sources, &calls, record_vertex);
   assert(draw.status == RP_VERTEX_UPLOAD_FAILED && draw.count == 2 && calls.count == 2);
}

/* The shader input boundary treats this record as an opaque callback context. */
struct mfrp_pipeline {
   unsigned accepted;
   bool indirect;
};

static bool
input_indirect(const struct mfrp_pipeline *p)
{
   return p->indirect;
}

static bool
input_float(const struct mfrp_pipeline *p, uint8_t loc)
{
   return loc & 1;
}

static void
accept_input(struct mfrp_pipeline *p, const struct mfrp_pipeline_desc *d, uint8_t loc, uint8_t kind, uint8_t components)
{
   uint8_t original = 0;
   assert(loc < 16 && p->accepted < (1u << loc));
   assert(components == rp_vertex_format(d->attr[loc].format, &original));
   const uint8_t scaled = reference_scaled(original);
   assert(kind == (scaled && input_float(p, loc) ? scaled : original));
   p->accepted |= 1u << loc;
}

static void
check_inputs(void)
{
   struct mfrp_pipeline_desc d = {.has_vertex_desc = 1};
   struct pectin_shader_inputs stages = {.vertex = true, .fragment = true};
   struct mfrp_pipeline p = {0};
   for (unsigned i = 0; i < 16; ++i) {
      d.attr[i].format = i % 2 ? 3 : 31;
      d.attr[i].buffer = i;
      d.layout[i].step_function = 1;
   }
   for (unsigned mask = 0; mask <= UINT16_MAX; ++mask) {
      stages.vertex_inputs = mask;
      p.accepted = 0;
      struct pectin_input_status status = pectin_render_inputs(stages, &d, &p, input_indirect, input_float, accept_input);
      assert(status.error == PECTIN_INPUT_READY && p.accepted == mask);
   }
   /* Make multiple checks fail and remove one failure at a time. */
   stages.vertex = false;
   stages.deferred = stages.msaa = stages.alpha_to_coverage = stages.alpha_to_one = true;
   stages.fetch = stages.outputs = 2;
   p.indirect = true;
   d.has_vertex_desc = 0;
   d.attr[4].format = 0;
   d.layout[4].step_function = 0;
   for (unsigned error = PECTIN_INPUT_WRONG_STAGES; error <= PECTIN_INPUT_CONSTANT_STEP; ++error) {
      p.accepted = 0;
      struct pectin_input_status status = pectin_render_inputs(stages, &d, &p, input_indirect, input_float, accept_input);
      assert(status.error == error);
      assert(p.accepted == (error >= PECTIN_INPUT_UNSUPPORTED_FORMAT ? 15u : 0u));
      switch (error) {
      case PECTIN_INPUT_WRONG_STAGES: stages.vertex = true; break;
      case PECTIN_INPUT_INDIRECT_RESOURCES: p.indirect = false; break;
      case PECTIN_INPUT_MISSING_COLOR: assert(status.index == 1); d.color[1].pixel_format = 70; break;
      case PECTIN_INPUT_ALPHA_OUTPUTS: stages.alpha_to_one = false; break;
      case PECTIN_INPUT_MULTISAMPLE_FETCH: stages.msaa = false; break;
      case PECTIN_INPUT_MISSING_DESCRIPTOR: d.has_vertex_desc = 1; break;
      case PECTIN_INPUT_UNSUPPORTED_FORMAT: assert(status.index == 4); d.attr[4].format = 31; break;
      case PECTIN_INPUT_CONSTANT_STEP: assert(status.index == 4); break;
      }
   }
   puts("Matched 65536 shader input masks and eight ordered diagnostics");
}

static void
check_vertex(void)
{
   for (unsigned f = 0; f <= UINT8_MAX; f++) {
      uint8_t kind = 0;
      unsigned components = rp_vertex_format(f, &kind);
      struct pectin_vertex_format format = pectin_render_vertex_format(f);
      assert(format.components == components && format.kind == kind && format.scaled == reference_scaled(kind));
   }
   /* Reuse a buffer after filling all five slots, then request a sixth. */
   const uint8_t buffers[] = {30, 0, 0, 5, 30, 17, 8, 17, 9};
   uint8_t indices[MFRP_MAX_ATTRS] = {0};
   memcpy(indices, buffers, sizeof(buffers));
   for (unsigned mode = 0; mode < 32; mode++) {
      struct mfrp_vertex_layout layouts[MFCS_MAX_BUFFERS] = {0};
      struct mfcs_buffer sources[MFCS_MAX_BUFFERS] = {0};
      for (unsigned buffer = 0; buffer < MFCS_MAX_BUFFERS; buffer++) {
         layouts[buffer] = (struct mfrp_vertex_layout){
            .stride = mode & 4 ? MFRP_STRIDE_DYNAMIC : 12 * buffer,
            .step_function = mode & 3,
            .step_rate = mode & 8 ? 0 : mode & 16 ? UINT32_MAX : 7,
         };
         sources[buffer] = (struct mfcs_buffer){
            .handle = 1, .bytes = indices, .bytes_len = buffer & 1, .attr_stride = 512 + buffer,
         };
      }
      struct vertex_calls calls = {0};
      const struct pectin_vertex_slots draw = pectin_bind_vertices(sizeof(buffers), indices, layouts, sources,
                                                                    &calls, record_vertex);
      assert(draw.status == RP_VERTEX_FULL && calls.count == 5);
      struct pectin_vertex_binding binding = {0};
      int slots[5] = {-1, -1, -1, -1, -1};
      for (unsigned i = 0; i < sizeof(buffers); i++) {
         uint8_t buffer = buffers[i];
         const struct mfrp_vertex_layout layout = layouts[buffer];
         uint32_t dynamic_stride = sources[buffer].attr_stride;
         binding = pectin_render_binding(binding, buffer, layout, dynamic_stride);
         int slot = -1;
         for (int k = 0; k < 5; k++)
            if (slots[k] == buffer || slots[k] < 0) {
               slot = k;
               break;
            }
         assert(binding.slot == (uint8_t)slot);
         bindings++;
         if (slot < 0) {
            assert(draw.count == i);
            break;
         }
         assert(draw.slots[i] == slot && draw.divisors[i] == binding.divisor);
         assert(calls.buffers[slot] == buffer && calls.strides[slot] == binding.stride);
         assert(binding.fresh == (slots[slot] < 0));
         slots[slot] = buffer;
         assert(binding.stride == (layout.stride == MFRP_STRIDE_DYNAMIC ? dynamic_stride : layout.stride));
         assert(binding.divisor == (layout.step_function == 2 ? (layout.step_rate ? layout.step_rate : 1) : 0));
      }
   }
}

static void
check_color(struct mfrp_color_desc c, enum mf_format fmt, unsigned flags)
{
   const bool msaa = flags & 1, alpha_to_one = flags & 2, blendable = flags & 4, software = flags & 8;
   unsigned index = flags & 16 ? 7 : 0;
   uint8_t mode = pectin_render_blend_mode(c, fmt, index, msaa, alpha_to_one, blendable);
   assert(mode == reference_mode(&c, fmt, index, msaa, alpha_to_one, blendable));
   struct pectin_shader_blend shader = pectin_render_shader_blend(c), expected_shader = reference_shader(&c);
   assert(!memcmp(&shader, &expected_shader, sizeof(shader)));
   struct mf_draw_rt rt = pectin_render_target(c, fmt, software), expected_rt = reference_draw(&c, fmt, software);
   assert(!memcmp(&rt, &expected_rt, sizeof(rt)));
   colors++;
}

static bool
blendable_format(enum mf_format format)
{
   assert(format == MF_FORMAT_RGBA8_UNORM);
   return true;
}

static void
check_pipeline_colors(void)
{
   const uint32_t counts[] = {0, 1, 2, 3, 4, 8, UINT32_MAX};
   for (unsigned i = 0; i < sizeof(counts) / sizeof(counts[0]); i++) {
      for (unsigned flags = 0; flags < 4; flags++) {
         struct pectin_samples s = pectin_render_samples(counts[i], flags & 1, flags & 2);
         assert(s.count == (counts[i] <= 1 ? 1 : counts[i] == 4 ? 4 : 0));
         assert(s.msaa == (counts[i] == 4));
         assert(s.coverage == (s.msaa && (flags & 1)));
         assert(s.mask == (s.msaa && (flags & 2)));
      }
   }
   struct mfrp_color_desc c[MFRP_MAX_RTS] = {
      [0] = {.pixel_format = 80, .write_mask = 15},
      [7] = {.pixel_format = 70, .blend = 1, .src_a = 16, .write_mask = 3},
   };
   struct pectin_color_plan plan = pectin_test_render_colors(c, true, false, false, blendable_format);
   assert(!plan.error && plan.count == 8 && plan.software);
   assert(plan.formats[0] == MF_FORMAT_BGRA8_UNORM && plan.formats[7] == MF_FORMAT_RGBA8_UNORM);
   assert(!memcmp(plan.colors, c, sizeof(c)));
   for (unsigned i = 0; i < plan.count; i++) {
      struct pectin_shader_blend expected = reference_shader(&c[i]);
      assert(!memcmp(&plan.blends[i], &expected, sizeof(expected)));
   }
   plan = pectin_test_render_colors(c, false, true, true, blendable_format);
   assert(!plan.error && plan.count == 8 && !plan.software);
   assert(!plan.colors[7].blend && !plan.colors[7].write_mask && !plan.colors[0].write_mask);
   c[7].src_a = 19;
   plan = pectin_test_render_colors(c, false, false, false, blendable_format);
   assert(plan.error == PECTIN_COLOR_BLEND && plan.failed == 7);
   c[4].pixel_format = 554;
   plan = pectin_test_render_colors(c, true, false, false, blendable_format);
   assert(plan.error == PECTIN_COLOR_XR && plan.failed == 4);
   c[2].pixel_format = UINT32_MAX;
   plan = pectin_test_render_colors(c, true, false, false, blendable_format);
   assert(plan.error == PECTIN_COLOR_FORMAT && plan.failed == 2);
}

static void
check_blend(void)
{
   for (unsigned fmt = 0; fmt <= MF_FORMAT_ASTC_12X12_SRGB; fmt++) {
      for (unsigned f = 0; f <= UINT8_MAX; f++) {
         assert(rp_target_blend_factor(fmt, f) == reference_target_factor(fmt, f));
         struct mfrp_color_desc c = { .pixel_format = 70, .write_mask = f, .blend = 1,
                                      .src_rgb = 1, .dst_rgb = 2, .src_a = 3, .dst_a = 4 };
         uint8_t *fields[] = {&c.src_rgb, &c.dst_rgb, &c.src_a, &c.dst_a, &c.op_rgb, &c.op_a};
         for (unsigned i = 0; i < 6; i++) {
            uint8_t saved = *fields[i];
            *fields[i] = f;
            check_color(c, fmt, 4);
            check_color(c, fmt, 8);
            *fields[i] = saved;
         }
         c.blend = 0;
         check_color(c, fmt, 0);
      }
   }
   for (unsigned flags = 0; flags < 128; flags++) {
      struct mfrp_color_desc c = { .pixel_format = flags & 32 ? 554 : 0, .blend = flags & 64, .write_mask = 14,
                                   .src_rgb = 9, .dst_rgb = 10, .src_a = 16, .dst_a = 18 };
      check_color(c, MF_FORMAT_BGR10_XR, flags);
   }
}

static void
check_primitives(void)
{
   for (unsigned flags = 0; flags < 32; flags++) {
      struct pectin_shader_io io = {flags & 1, flags & 2, flags & 4};
      bool vertex_only = flags & 8, flip = flags & 16;
      for (unsigned metal = 0; metal <= UINT8_MAX; metal++) {
         struct pectin_primitive predicted = pectin_render_predict(io, metal);
         bool points = metal == 1;
         assert(predicted.points == (points && (io.writes_point_size || io.reads_point_coord)));
         assert(predicted.layer_prim == (io.writes_layer ? 1 + (points ? MF_GS_PRIM_POINTS :
                                          metal == 2 ? MF_GS_PRIM_LINES : MF_GS_PRIM_TRIANGLES) : 0));
         for (unsigned fill = 0; fill < 3; fill++) {
            for (unsigned restart = 0; restart < 4; restart++) {
               struct pectin_primitive p = pectin_render_primitive(io, metal, vertex_only, fill, flip, restart);
               struct pectin_primitive ref = reference_primitive(io, metal, vertex_only, fill, flip, restart);
               assert(p.kind == ref.kind);
               if (p.kind != UINT8_MAX)
                  assert(!memcmp(&p, &ref, sizeof(p)));
               primitives++;
            }
         }
      }
   }
}

static void
check_raster(void)
{
   const float biases[] = {0, -0.0f, 0.25f, -1, INFINITY, NAN};
   struct mfrp_draw_state st = {
      .viewport = {-0.0, -1.0 / 7, 16777217, 4096.25, 1.0 / 3, 1},
      .depth_bias_clamp = -2, .depth_bounds_min = 0.25f, .depth_bounds_max = 0.875f,
      .stencil_front = {7, 1, 0, 2, 0x7f, 0xfe}, .stencil_ref_front = 0x1234,
   };
   unsigned cases = 0;
   for (unsigned flags = 0; flags < 256; ++flags) {
      const bool has_zs = flags & 1, depth = flags & 2, stencil = flags & 4;
      st.depth_write = flags & 8;
      st.depth_bounds = flags & 16;
      st.stencil_enabled = flags & 32;
      st.provoking_last = flags & 64;
      struct mfrp_draw dr = {.indexed = flags & 128};
      for (unsigned i = 0; i <= UINT8_MAX; ++i) {
         st.has_scissor = i % 5;
         st.scissor[0] = i % 5 == 4 ? UINT32_MAX : 2;
         st.scissor[1] = i % 5 == 4 ? UINT32_MAX - 5 : 3;
         st.scissor[2] = i % 5 == 1 ? 0 : 7;
         st.scissor[3] = i % 5 == 2 ? 0 : 11;
         st.depth_compare = i % 8;
         st.depth_clamp = i & 8;
         st.depth_bias = biases[i % 6];
         st.depth_slope = biases[i / 6 % 6];
         st.stencil_back = st.stencil_front;
         st.stencil_back.write_mask ^= i & 1;
         st.stencil_ref_back = (i & 2) ? 0x1235 : 0xfe34;
         st.cull_mode = i % 4;
         st.winding = i / 4 % 3;
         st.fill_mode = i / 12 % 4;
         dr.index_type = i % 3;
         struct mf_draw expected, actual;
         memset(&expected, 0, sizeof(expected));
         memset(&actual, 0, sizeof(actual));
         bool draw = reference_raster(&expected, &st, &dr, has_zs, depth, stencil);
         assert(rp_set_viewport(&actual, &st) == draw);
         if (draw) {
            if (has_zs)
               rp_set_depth_stencil(&actual, &st, depth, stencil);
            rp_set_raster(&actual, &st, &dr);
         }
         assert(!memcmp(&actual, &expected, sizeof(actual)));
         ++cases;
      }
   }
   printf("Matched %u raster states and empty-scissor decisions\n", cases);
}

static void
check_stencil(void)
{
   for (unsigned i = 0; i <= UINT8_MAX; i++) {
      const struct mfrp_stencil_face f = {i & 7, i, i ^ 1, 255 - i, i + 1, i + 2};
      const uint32_t ref = 0x12345600 + i;
      struct mf_stencil_face face = pectin_render_stencil_faces(f, f, ref, ref).front;
      const struct mf_stencil_face expected = {
         f.compare, rp_stencil_op(f.fail), rp_stencil_op(f.depth_fail), rp_stencil_op(f.pass),
         f.read_mask, f.write_mask, (uint8_t)ref,
      };
      assert(!memcmp(&face, &expected, sizeof(face)));
   }
}

/* Compare every front/back mask pair with the mfrp_draw loop at 525abd5. */
static void
check_stencil_draws(void)
{
   for (unsigned front = 0; front <= UINT8_MAX; ++front) {
      for (unsigned back = 0; back <= UINT8_MAX; ++back) {
         for (unsigned depth = 0; depth <= 1; ++depth) {
            struct pectin_stencil_draws expected = {0};
            for (unsigned n = 0; n <= 8; ++n) {
               if (n && !((front | back) & (1u << (n - 1))))
                  continue;
               expected.steps[expected.count++] = (struct pectin_stencil_step){
                  .number = n, .reference = n ? 255 : 0, .depth_write = !n && depth,
                  .front = n ? front & (1u << (n - 1)) : front,
                  .back = n ? back & (1u << (n - 1)) : back,
               };
            }
            const struct pectin_stencil_draws actual = pectin_render_stencil_draws(front, back, depth);
            assert(!memcmp(&expected, &actual, sizeof(expected)));
         }
      }
   }
   puts("Matched 131072 stencil draw sequences");
}

/* Ordered callbacks from mfrp_draw and rp_draw at dd643d6. A split frees
 * the previous job's copies, so texture binding must follow it. */
struct draw_action {
   uint8_t step;
   uint32_t argument, result;
};
struct draw_trace {
   const struct draw_action *next, *end;
   struct pectin_draw_budget budget;
   struct pectin_stencil_draws stencil;
};

static void
draw_stencil(void *context, struct pectin_stencil_step step)
{
   struct draw_trace *trace = context;
   assert(trace->stencil.count < 9);
   trace->stencil.steps[trace->stencil.count++] = step;
}

static uint32_t
draw_step(void *context, uint8_t step, uint32_t argument)
{
   struct draw_trace *trace = context;
   assert(trace->next < trace->end);
   const struct draw_action *action = trace->next++;
   assert(action->step == step && action->argument == argument);
   return action->result;
}

static struct pectin_draw_budget
draw_budget(void *context)
{
   struct draw_trace *trace = context;
   assert(trace->next < trace->end && trace->next->step == RP_DRAW_SPLIT_RESOURCES);
   return trace->budget;
}

static void
check_draw_batch(void)
{
   struct pectin_draw_batch batch = {
      .samples = 1, .pass_samples = 1, .targets = 2, .layers = 2, .reads_addresses = {true, false},
      .vertex_read_only = true, .fragment_read_only = true, .fixed_position = true, .stencil = true,
      .front_compare = 7, .back_compare = 7, .front_pass = 2, .back_pass = 2, .depth_compare = 7,
      .front_mask = 5, .back_mask = 4, .depth_write = true,
   };
   const struct draw_action actions[] = {
      {RP_DRAW_NONEMPTY, 0, 1}, {RP_DRAW_PREPARE, 0, 1}, {RP_DRAW_VALUES_VARIANT, 0, 0},
      {RP_DRAW_GENERAL_VARIANT, 0, 1}, {RP_DRAW_LOCK}, {RP_DRAW_PARAMS, 0, 1},
      {RP_DRAW_BIND_VERTEX, 0, 1}, {RP_DRAW_BIND_FRAGMENT, 0, 1}, {RP_DRAW_BIND_USED, 1, 1},
      {RP_DRAW_TARGETS, 0, 2}, {RP_DRAW_VIEWPORT, 0, 1}, {RP_DRAW_VISIBILITY, 0, 17},
      {RP_DRAW_COUNTER, 16, 1}, {RP_DRAW_VERTICES, 0, 1}, {RP_DRAW_SPLIT_RESOURCES, 0, 1},
      {RP_DRAW_BIND_TEXTURE, 0, 1}, {RP_DRAW_BIND_TEXTURE, 1, 1}, {RP_DRAW_HAS_ROOM, 66048, 1},
      {RP_DRAW_BUFFERS, 0, 64}, {RP_DRAW_ENCODE, 0, 1}, {RP_DRAW_BOUNDS_SLOT, 0, 64},
      {RP_DRAW_FIXED, 63, 0}, {RP_DRAW_CLIP, 63}, {RP_DRAW_FINISH, 1},
      /* Fail the second subdraw before any allocation. Do not try the third. */
      {RP_DRAW_NONEMPTY, 0, 1}, {RP_DRAW_PREPARE, 0, 1}, {RP_DRAW_VALUES_VARIANT, 0, 0},
      {RP_DRAW_GENERAL_VARIANT, 0, 0}, {RP_DRAW_LOCK}, {RP_DRAW_FINISH, 0},
   };
   struct draw_trace trace = {
      .next = actions, .end = actions + sizeof(actions) / sizeof(*actions),
      .budget = {.draws = 2, .units = 2, .buffers = 60, .new_buffers = 2, .new_copies = 2,
                 .transient_depth = true},
   };
   assert(!pectin_render_draw_batch(batch, &trace, draw_stencil, draw_step, draw_budget));
   assert(trace.next == trace.end && trace.stencil.count == 2);
   const struct pectin_stencil_draws steps = pectin_render_stencil_draws(5, 4, true);
   assert(!memcmp(trace.stencil.steps, steps.steps, 2 * sizeof(*steps.steps)));

   /* The same batch with an illegal back-face operation never reaches the first draw. */
   const struct draw_action invalid = {RP_DRAW_REPORT, RP_DRAW_BAD_STENCIL};
   trace = (struct draw_trace){.next = &invalid, .end = &invalid + 1};
   batch.back_pass = 1;
   assert(!pectin_render_draw_batch(batch, &trace, draw_stencil, draw_step, draw_budget));
   assert(trace.next == trace.end && !trace.stencil.count);
}

static struct pectin_position
read_position(const void *context, uint32_t i)
{
   const struct pectin_position *positions = context;
   return positions[i];
}

static void
check_coverage(void)
{
   const struct pectin_transform identity = {{1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1}};
   const float values[] = {-INFINITY, -65536, -8192, -8, -2, -1, -0.0f, 0.125f, 1, 2, 8, 8192, 65536, INFINITY, NAN};
   struct pectin_position vertices[192];
   for (unsigned i = 0; i < 192; i++)
      vertices[i] = (struct pectin_position){{(int)(i % 17) / 8.0f - 1, (int)(i % 33) / 16.0f - 1, 0, 1}};
   unsigned cases = 0;
   for (unsigned n = 3; n <= 192; n++) {
      for (unsigned strip = 0; strip < 2; strip++) {
         for (unsigned k = 0; k <= 20; k++) {
            struct pectin_transform matrix = identity;
            struct pectin_position saved = vertices[n - 1];
            float value = values[n % (sizeof(values) / sizeof(values[0]))];
            if (k < 16)
               matrix.m[k] = value;
            else if (k < 20)
               vertices[n - 1].v[k - 16] = value;
            const unsigned width = n % 2 ? 8192 : 1729, height = n % 2 ? 877 : 8192;
            struct pectin_coverage expected = {0};
            bool ok = reference_coverage(&expected, &matrix, width, height, n, strip, vertices);
            struct pectin_coverage got = pectin_render_coverage(matrix, width, height, n, strip, vertices, read_position);
            assert(ok == (got.count != 0) && expected.count == got.count);
            assert(!memcmp(expected.rects, got.rects, got.count * sizeof(*got.rects)));
            vertices[n - 1] = saved;
            cases++;
         }
      }
   }
   printf("Matched %u WindowServer coverage cases\n", cases);
}

struct fragment_trace {
   uint8_t steps[16], count;
   bool hit;
};

static bool
fragment_step(void *context, uint8_t step)
{
   struct fragment_trace *t = context;
   assert(t->count < sizeof(t->steps));
   t->steps[t->count++] = step;
   return step == RP_FS_PACK || (step == RP_FS_READ && t->hit);
}

static void
check_fragment_loads(void)
{
   uint8_t config[MFRP_MAX_CONFIG], lanes[16][8];
   for (unsigned i = 0; i < sizeof(config); ++i)
      config[i] = i + 1;
   for (unsigned bytes = 1; bytes <= 8; bytes *= 2) {
      for (unsigned n = 1; n <= 16; ++n) {
         for (unsigned at = 0; at <= sizeof(config); ++at) {
            struct pectin_fragment_load load = {0, at, 8 * bytes, n};
            memset(lanes, 0xff, sizeof(lanes));
            bool ok = pectin_fragment_config(load, config, sizeof(config), lanes);
            assert(ok == (at + n * bytes <= sizeof(config)));
            for (unsigned i = 0; i < 16; ++i)
               for (unsigned j = 0; j < 8; ++j)
                  assert(lanes[i][j] == (!ok ? 255 : i < n && j < bytes ? config[at + i * bytes + j] : 0));
         }
      }
   }
   const struct rp_field fields[RP_MAX_FIELDS] = {{.offset = 8, .buffer = 1, .bytes = 4}};
   const uint8_t key[RP_MAX_FIELDS / 4] = {RP_ONE_FLOAT};
   const struct pectin_fragment_load load = {1, 4, 32, 3};
   uint8_t values[16];
   assert(pectin_fragment_values(load, fields, 1, key, values));
   assert(values[0] == RP_ANY && values[1] == RP_ONE_FLOAT && values[2] == RP_ANY);
   assert(!pectin_fragment_config(load, config, sizeof(config), lanes));

   struct fragment_trace t = {0};
   assert(!pectin_fragment_fields(249, 250, &t, fragment_step) && !t.count);
   assert(pectin_fragment_fields(250, 250, &t, fragment_step));
   const uint8_t fold[] = {RP_FS_CLONE, RP_FS_CONSTANT_FOLDING, RP_FS_DEAD_CF, RP_FS_REMOVE_PHIS,
                           RP_FS_COPY_PROP, RP_FS_DCE};
   assert(t.count == sizeof(fold) && !memcmp(t.steps, fold, sizeof(fold)));
   t = (struct fragment_trace){0};
   pectin_fragment_shader(true, 4, key, &t, fragment_step);
   const uint8_t miss[] = {RP_FS_READ, RP_FS_CLONE, RP_FS_CONFIG, RP_FS_VALUES, RP_FS_CONSTANT_FOLDING,
                           RP_FS_DEAD_CF, RP_FS_REMOVE_PHIS, RP_FS_COPY_PROP, RP_FS_DCE, RP_FS_ALGEBRAIC,
                           RP_FS_CSE, RP_FS_PACK, RP_FS_STORE, RP_FS_FINISH};
   assert(t.count == sizeof(miss) && !memcmp(t.steps, miss, sizeof(miss)));
   t = (struct fragment_trace){.hit = true};
   pectin_fragment_shader(true, 4, key, &t, fragment_step);
   assert(t.count == 1 && t.steps[0] == RP_FS_READ);
}

struct template_trace {
   uint8_t steps[3], count;
   unsigned failures;
};

static bool
template_step(void *context, uint8_t step)
{
   struct template_trace *t = context;
   assert(t->count < sizeof(t->steps));
   t->steps[t->count++] = step;
   return !(t->failures & (1u << step));
}

static void
check_pipeline_lifetime(void)
{
   for (unsigned owners = 1; owners <= 16; owners++) {
      for (unsigned jobs = 0; jobs <= 16; jobs++) {
         for (unsigned early = 0; early <= jobs; early++) {
            struct pectin_pipeline_refs refs = pectin_pipeline_refs((struct pectin_pipeline_refs){0}, RP_REF_CREATE);
            for (unsigned i = 1; i < owners; ++i)
               refs = pectin_pipeline_refs(refs, RP_REF_SHARE);
            for (unsigned i = 0; i < jobs; ++i)
               refs = pectin_pipeline_refs(refs, RP_REF_QUEUE);
            assert(refs.creators == owners && refs.total == owners + jobs && !refs.destroyed);
            for (unsigned i = 0; i < early; ++i)
               refs = pectin_pipeline_refs(refs, RP_REF_RELEASE);
            for (unsigned i = owners; i; --i) {
               refs = pectin_pipeline_refs(refs, RP_REF_CLOSE);
               assert(refs.creators == i - 1 && refs.destroyed == (i == 1));
               assert(refs.total == i + jobs - early);
               refs = pectin_pipeline_refs(refs, RP_REF_RELEASE);
            }
            for (unsigned i = early; i < jobs; ++i) {
               assert(refs.destroyed && refs.total == jobs - i);
               refs = pectin_pipeline_refs(refs, RP_REF_RELEASE);
            }
            assert(!refs.total && !refs.creators && refs.destroyed);
         }
      }
   }
}

static void
check_templates(void)
{
   struct pectin_template_header h;
   assert(pectin_template_header(1, (8u << 20) - 1, 32, &h));
   assert(h.vs_size == 1 && h.fs_size == (8u << 20) - 1 && h.varying_count == 32 && !h.reserved);
   assert(!pectin_template_header(1, 8u << 20, 32, &h));
   for (unsigned flags = 0; flags < 512; ++flags) {
      h = (struct pectin_template_header){flags & 1 ? 0 : 41, flags & 2 ? 0 : 59, flags & 4 ? 33 : 32,
                                          flags & 8 ? 0 : UINT32_MAX};
      struct template_trace t = {.failures = flags >> 7};
      unsigned payload = h.vs_size + h.fs_size + !!(flags & 16);
      bool ok = pectin_restore_templates(h, payload, flags & 32 ? 4 : 0, flags & 64 ? 0 : 4, &t, template_step);
      if (flags & (1 | 2 | 4 | 16 | 32 | 64)) {
         assert(!ok && !t.count);
         continue;
      }
      assert(t.steps[0] == RP_TEMPLATE_COPY && ok == !t.failures);
      if (!(t.failures & 1)) assert(t.steps[1] == RP_TEMPLATE_CLONE);
      if (!ok) assert(t.steps[t.count - 1] == RP_TEMPLATE_RESET);
      assert(t.count == (t.failures == 2 ? 3 : 2));
   }
   for (unsigned flags = 0; flags < 32; ++flags) {
      bool hit = flags & 1, cacheable = flags & 2;
      struct template_trace t = {.failures = (flags >> 2) << RP_TEMPLATE_PACK_VS};
      bool ok = pectin_finish_templates(hit, cacheable, &t, template_step);
      assert(ok == (hit || !(flags & 12)));
      if (hit) {
         assert(t.count == 1 && t.steps[0] == RP_TEMPLATE_RELEASE);
         continue;
      }
      assert(t.steps[0] == RP_TEMPLATE_PACK_VS);
      assert(t.count == (flags & 4 ? 1 : ok && cacheable ? 3 : 2));
      if (!(flags & 4)) assert(t.steps[1] == RP_TEMPLATE_PACK_FS);
      if (ok && cacheable) assert(t.steps[2] == RP_TEMPLATE_STORE);
   }
}

static void
check_constants(void)
{
   for (unsigned raw = 0; raw <= 1; raw++) {
      for (unsigned trial = 0; trial <= 130; trial++) {
         uint64_t set[2] = {0};
         if (trial < 128)
            set[trial / 64] = UINT64_C(1) << (trial % 64);
         if (trial == 128)
            set[0] = set[1] = UINT64_MAX;
         if (trial == 129)
            set[0] = set[1] = UINT64_C(0xa55aa55a5aa55aa5);
         unsigned width = raw ? 16 : 4;
         uint8_t values[128 * 16];
         struct mf_air_constants expected = {0}, actual;
         memset(&actual, 0xab, sizeof(actual));
         for (unsigned i = 0; i < 128; i++) {
            if (!(set[i / 64] & (UINT64_C(1) << (i % 64))))
               continue;
            uint8_t *row = values + i * width;
            for (unsigned k = 0; k < width; k++)
               row[k] = i * 7 + k;
            mf_air_constant_set(&expected, i, row, width);
         }
         bool any = set[0] || set[1];
         if (!any) memset(&expected, 0xab, sizeof(expected));
         assert(pectin_pack_constants(set, any ? values : NULL, raw, &actual) == any);
         assert(!memcmp(&actual, &expected, sizeof(expected)));
      }
   }
}

int
main(void)
{
   check_pipeline_lifetime();
   check_fragment_loads();
   check_templates();
   check_constants();
   check_vertex_finish();
   check_schedule();
   check_translation_steps();
   check_variant_steps();
   check_draw_poll();
   puts("Matched 18 translation, 176 variant and 80 draw polling traces");
   check_pipeline_keys();
   check_specialization();
   check_coverage();
   check_vertex();
   check_vertex_uploads();
   check_inputs();
   check_pipeline_colors();
   check_blend();
   check_primitives();
   check_raster();
   check_stencil();
   check_stencil_draws();
   check_draw_batch();
   printf("Matched 256 vertex formats, %u bindings, %u color records, %u primitive cases and 256 stencil faces\n",
          bindings, colors, primitives);
   return 0;
}
