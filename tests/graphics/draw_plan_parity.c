#include "draw_plan.h"
#include "params.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>

static bool mfws_off(const char *name) { (void)name; return false; }
static bool ycc2p_plain(const float m[12]) { (void)m; return true; }

#include "pipeline.h"
#include "draw_plan_reference.inc"

static void inputs(void)
{
   const uint32_t widths[] = {16, 256 << 10, (256 << 10) + 1, 10 << 20, (10 << 20) + 1, 64 << 20, (64 << 20) + 1};
   for (unsigned i = 0; i < sizeof(widths) / sizeof(widths[0]); ++i) {
      for (unsigned j = 0; j < sizeof(widths) / sizeof(widths[0]); ++j) {
         const uint32_t sizes[] = {widths[i], widths[j]};
         for (unsigned hits = 0; hits < 4; ++hits) {
            struct pectin_draw_inputs plan = {0};
            struct pectin_reservation reservation = {0};
            bool big = false, miss = false, rejected = false;
            for (int t = 0; t < 2; ++t) {
               const uint32_t w = sizes[t];
               const struct pectin_surface src = {
                  .width = w, .height = 1, .pitch = w, .len = w, .fmt = MFWS_FMT_R8, .cpu = 1,
               };
               const char *why = pectin_draw_input(&plan, t, src, MFWS_OP_IMG, 7);
               const struct pectin_stage_plan stage = pectin_stage_plan((struct pectin_image){w, 1, 0, 0, MFWS_FMT_R8}, big);
               if (stage.kind == PECTIN_STAGE_INVALID || stage.kind == PECTIN_STAGE_CONFLICT) {
                  assert(why && !strcmp(why, stage.kind == PECTIN_STAGE_INVALID ? "tex-too-big" : "two-big-tex"));
                  rejected = true;
                  break;
               }
               assert(!why && !memcmp(&plan.stages[t], &stage, sizeof(stage)));
               plan.hits[t] = hits & (1u << t);
               if (stage.kind == PECTIN_STAGE_CACHE) {
                  big = true;
                  miss = !plan.hits[t];
               } else {
                  reservation = pectin_reserve(reservation, stage.bytes, plan.hits[t]);
               }
            }
            if (!rejected) {
               assert(pectin_reserve_inputs(&plan) == pectin_ring_fits(reservation));
               assert(plan.big_miss == miss && !memcmp(&plan.reservation, &reservation, sizeof(reservation)));
            }
         }
      }
   }
   struct pectin_draw_inputs plan = {0};
   struct pectin_surface src = {.width = 8, .height = 1, .pitch = 8, .len = 8, .fmt = MFWS_FMT_R8};
   assert(!strcmp(pectin_draw_input(&plan, 1, src, MFWS_OP_IMG, 7), "tex-cpu-bounds"));
   src.va = 4096;
   src.handle = 7;
   assert(!strcmp(pectin_draw_input(&plan, 1, src, MFWS_OP_IMG, 7), "tex-alias-dst"));
   assert(!pectin_draw_input(&plan, 1, src, MFWS_OP_IMG, 8));
   assert(pectin_reserve_inputs(&plan) && !plan.reservation.total && !plan.big_miss);
}

static void actions(void)
{
   struct mf_bo buffers[4] = {0};
   struct mf_bo *bos[64];
   const struct pectin_draw_plan plan = {.vertex_bytes = 240, .param_bytes = 2048};
   for (unsigned flags = 0; flags < 256; ++flags) {
      const bool readers[24] = {[23] = flags & 1};
      const struct pectin_draw_inputs inputs = {.big_miss = flags & 2, .reservation = {16, 0, 16}};
      for (unsigned i = 0; i < 64; ++i)
         bos[i] = (flags & 4) ? &buffers[i % 3] : &buffers[3];
      for (unsigned n = 56; n <= 64; ++n) {
         for (unsigned limit = 0; limit < 5; ++limit) {
            struct pectin_draw_room room = {
               .streams = {buffers, buffers + 1, buffers + 2}, .active = flags & 8,
               .cache_used = flags & 16, .second_store = flags & 32, .copy = flags & 64,
               .commands_fit = flags & 128, .count = n,
               .usage = {.vertex = (512 << 10) - 240, .params = (148 << 10) - 2048, .small = (1 << 20) - 16},
               .foreign = 38,
            };
            if (limit == 1) room.usage.vertex++;
            if (limit == 2) room.usage.params++;
            if (limit == 3) room.usage.small++;
            if (limit == 4) room.foreign++;
            assert(pectin_draw_action(&plan, &inputs, &room, readers, room.active ? bos : NULL) ==
                   reference_action(plan, inputs, room, readers, bos));
         }
      }
   }
}

static void draws(void)
{
   struct mf_render_pipeline pipeline = {0};
   struct mf_surface tile = {0};
   struct mf_bo buffers[4] = {0};
   uint8_t vertices[360], params[3 * PARAM_STRIDE], pixels[3 * 16];
   memset(vertices, 0x7b, sizeof(vertices));
   for (unsigned i = 0; i < sizeof(params); ++i)
      params[i] = (uint8_t)(i + i / PARAM_STRIDE);
   for (unsigned i = 0; i < sizeof(pixels); ++i)
      pixels[i] = (uint8_t)(i + 1);
   struct mf_draw md, expected;
   struct pectin_draw_bindings bindings = {
      .pipeline = &pipeline, .vertex = buffers, .params = buffers + 1,
      .vertex_offset = 120, .param_offset = 2048, .width = 1024, .height = 769, .count = 6,
   };
   draw_record(&md, bindings, NULL);
   reference_record(&expected, bindings, NULL);
   assert(!memcmp(&md, &expected, sizeof(md)));

   struct pectin_draw_progress progress = {0};
   uint32_t ops = 0, vb_used = 0, param_used = 0, count = 0;
   for (int op = 0; op < MFWS_OP_COUNT; ++op) {
      for (int fmt = MFWS_FMT_BGRA8; fmt <= MFWS_FMT_RG16U; ++fmt) {
         for (unsigned flags = 0; flags < 64; ++flags) {
            struct pectin_raster bl = {
               .status = PECTIN_DRAW, .hw = flags & 1, .sb = flags & 2, .wdis = flags & 4,
               .ntri = 1 + flags % 3, .custom = !!(flags & 8), .f = {1, 2, 3, 4, 5, 6},
            };
            struct pectin_pipeline p = {
               .op = op, .target = fmt, .hardware_blend = bl.hw, .shader_blend = bl.sb, .taps = 4,
               .inputs = {flags & 16 ? MFWS_IN_DST : MFWS_IN_TEX, flags & 32 ? MFWS_IN_DST : MFWS_IN_TEX},
            };
            const bool wide = flags & 1, cropped = flags & 2;
            const uint32_t prior = (flags & 4) ? 1u << MFWS_OP_BLUR : 1;
            const uint64_t textures = (uint64_t)(flags & 1) << 47 | (uint64_t)(flags & 2) << 52;
            const uint32_t blocks = !!KEY_CPROG(textures, 0) + !!KEY_CPROG(textures, 1);
            const struct pectin_draw_plan plan = pectin_plan_draw(&p, &bl, textures, blocks, wide, cropped, prior);
            const struct pectin_draw_plan ref = reference_plan(p, bl, textures, blocks, wide, cropped, prior);
            assert(plan.picture_key == ref.picture_key && plan.pipeline_key == ref.pipeline_key);
            assert(plan.param_bytes == ref.param_bytes && plan.vertex_bytes == ref.vertex_bytes);
            assert(plan.tiled == ref.tiled && plan.opaque == ref.opaque);
            bindings.tiled = plan.tiled ? &tile : NULL;
            bindings.count = flags & 1 ? 3 : 3 * bl.ntri;
            bindings.clip = (struct mf_rect){-1, 5, 992, 730};
            bindings.textures[0] = flags & 1 ? buffers + 2 : NULL;
            bindings.textures[1] = flags & 2 ? buffers + 3 : NULL;
            bindings.texture_offsets[0] = (flags & 1) * 64;
            bindings.texture_offsets[1] = (flags & 2) * 192;
            memset(&md, 0xcd, sizeof(md));
            draw_record(&md, bindings, &bl);
            reference_record(&expected, bindings, &bl);
            assert(!memcmp(&md, &expected, sizeof(md)));
            struct pectin_pixels data = {.vertices = vertices, .params = params};
            if (bindings.textures[0]) {
               data.packed[0] = pixels;
               data.sources[0] = (struct pectin_sample){
                  .width = 3, .height = 3, .pitch = 16, .cached = flags & 16,
                  .format = flags & 4 ? MFWS_FMT_X420 : MFWS_FMT_BGRA8,
               };
            }
            if (bindings.textures[1]) {
               data.sources[1] = (struct pectin_sample){
                  .handle = 7, .va = 4096, .offset = 32, .clean = !(flags & 32),
                  .generation = flags & 16 ? 0 : UINT64_C(0x7654321098),
               };
            }
            assert(pectin_hash_draw(19, &plan, &md, &bl, &data, hash_bytes) ==
                   reference_hash(19, ref, &expected, bl, data));
            const bool first = op == MFWS_OP_BLUR && !(ops & (1u << op));
            assert(pectin_record_draw(&progress, op, bindings.count, plan.param_bytes) == first);
            ops |= 1u << op;
            vb_used += 40 * bindings.count;
            param_used += plan.param_bytes;
            ++count;
            assert(progress.ops == ops && progress.draws == count);
            assert(progress.vb_used == vb_used && progress.param_used == param_used);
         }
      }
   }
   printf("PASS %u compositor plans, draw records and picture hashes\n", count);
}

int main(void)
{
   inputs();
   actions();
   draws();
   const float offsets[16] = {0, -0.125f, NAN, 0.25f, 0.75f, 0, -0.25f, 0.75f, 0.95f, -0.65f, 1, 0.5f, 0, -2, 3, 0};
   float reach = 0;
   for (unsigned i = 0; i < 8; ++i) {
      reach = fmaxf(reach, fmaxf(fabsf(offsets[2 * i]) * 555, fabsf(offsets[2 * i + 1]) * 339));
      assert(pectin_blur_reach(offsets, i + 1, 555, 339) == (int)(reach + 0.5f));
   }
   return 0;
}
