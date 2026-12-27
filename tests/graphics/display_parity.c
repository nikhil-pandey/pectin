#include "display.h"
#include <assert.h>
#include <stdio.h>

#include "display_reference.inc"

static const struct mfws_surface source = {
   .handle = 17, .va = 4096, .width = 640, .height = 480, .pitch = 5120, .len = 4096 * 1024,
   .bpp = 8, .fmt = MFWS_FMT_RGBA16F,
};
static const struct mfws_surface display = {
   .handle = 42, .va = 65536, .width = 640, .height = 480, .pitch = 2560, .len = 2048 * 1024,
   .bpp = 4, .fmt = MFWS_FMT_BGRA8,
};

static void
compare_lookup(const struct pectin_displays *table, const struct reference_displays *ref, struct mfws_surface src)
{
   const struct mfws_surface *expected = reference_find(ref, &src);
   const struct pectin_scanout *actual = pectin_find_scanout(table, target_key(&src));
   assert(!!actual == !!expected);
   if (!expected)
      return;
   assert(actual->client.handle == expected->handle && actual->client.va == expected->va);
   assert(actual->client.size == expected->len && actual->offset == expected->bo_offset);
   assert(actual->client.clean == !!expected->gpu_clean && actual->client.no_post_sync == !!expected->no_post_sync);
   assert(!actual->client.surface_id && !actual->client.generation);
   assert(actual->width == expected->width && actual->height == expected->height && actual->pitch == expected->pitch);
}

static void pairing(void)
{
   struct pectin_displays table = {.next = UINT32_MAX - 8};
   struct reference_displays ref = {.next = UINT32_MAX - 8};
   struct mfws_surface history[64] = {0};
   for (unsigned i = 0; i < 64; ++i) {
      struct mfws_surface src = source, dst = display;
      src.handle += i / 4;
      src.va += (i % 4) / 2 * 1024;
      src.bo_offset += i * 4;
      src.fmt = i & 1 ? MFWS_FMT_RGBA16F : MFWS_FMT_BGRA8;
      dst.handle += i % 5;
      dst.va += i * 16;
      dst.bo_offset = i * 4;
      dst.gpu_clean = i & 1;
      dst.no_post_sync = i & 2;
      if (i % 7 == 0)
         dst.len = 16;
      history[i] = src;
      reference_pair(&ref, &src, &dst);
      if (pectin_display_pair(display_fields(&src), display_storage(&dst)))
         pectin_pair_scanout(&table, target_key(&src), scanout_storage(&dst));
      assert(table.next == ref.next);
      if (i % 9 == 8) {
         reference_forget(&ref, dst.handle);
         pectin_forget_scanout(&table, dst.handle);
      }
      for (unsigned j = 0; j <= i; ++j)
         compare_lookup(&table, &ref, history[j]);
   }
}

static void presentation(void)
{
   const int counts[] = {-1, 0, 1, 2, 96, 97};
   for (int fmt = MFWS_FMT_BGRA8; fmt <= MFWS_FMT_RGBA16F; ++fmt) {
      for (unsigned flags = 0; flags < 64; ++flags) {
         struct mfws_surface src = source;
         src.fmt = fmt;
         if (flags & 1) src.handle = 0;
         const struct pectin_output output = {
            .handle = display.handle + !!(flags & 2), .draws = flags & 4, .second = flags & 8,
            .stored = flags & 16, .copy = flags & 32,
         };
         assert(pectin_display_in_use(output, display.handle) ==
                ((output.second || output.copy) && output.handle == display.handle));
         for (unsigned change = 0; change <= 10; ++change) {
            struct mfws_surface dst = src;
            switch (change) {
            case 1: dst.handle++; break;
            case 2: dst.va++; break;
            case 3: dst.bo_offset++; break;
            case 4: dst.width++; break;
            case 5: dst.height++; break;
            case 6: dst.pitch++; break;
            case 7: dst.fmt++; break;
            case 8: dst.alpha_off++; break;
            case 9: dst.alpha_pitch++; break;
            case 10: dst.gen++; dst.len++; dst.surface_id++; dst.gpu_clean++; dst.bpp++; break;
            }
            assert(same_surface(&dst, &src) == reference_same(&dst, &src));
            for (unsigned i = 0; i < sizeof(counts) / sizeof(counts[0]); ++i) {
               const uint32_t mode = pectin_presentation(output, target_key(&dst), target_key(&src),
                                                         display.handle, counts[i]);
               assert(mode == reference_presentation(output, &dst, &src, display.handle, counts[i]));
            }
         }
      }
   }
   for (uint32_t mode = PECTIN_PRESENT_COPY; mode <= PECTIN_PRESENT_STANDALONE; ++mode) {
      struct pectin_draw_progress progress = {120, 2048, 7, 3};
      pectin_record_display(&progress, mode);
      assert(progress.ops == (3u | (1u << 31)));
      assert(progress.draws == (mode == PECTIN_PRESENT_COPY ? 7 : mode == PECTIN_PRESENT_CONVERT ? 8 : 1));
      assert(progress.vb_used == (mode == PECTIN_PRESENT_CONVERT ? 360 : 120));
      assert(progress.param_used == (mode == PECTIN_PRESENT_CONVERT ? 3072 : 2048));
   }
}

static void conversion(void)
{
   const uint32_t vertices[] = {0, 2048 - 240, 2048 - 239, (512 << 10) - 240, (512 << 10) - 239};
   const uint32_t params[] = {0, 3072, 3073, (148 << 10) - 1024, (148 << 10) - 1023};
   struct mf_bo buffers[4] = {0};
   struct mf_bo *bos[64];
   for (unsigned flags = 0; flags < 32; ++flags) {
      for (unsigned i = 0; i < 64; ++i)
         bos[i] = i < 3 && (flags & (1u << i)) ? &buffers[i] : &buffers[3];
      for (unsigned count = 56; count <= 64; ++count) {
         for (unsigned v = 0; v < sizeof(vertices) / sizeof(vertices[0]); ++v) {
            for (unsigned p = 0; p < sizeof(params) / sizeof(params[0]); ++p) {
               struct pectin_draw_room room = {
                  .active = flags & 8, .commands_fit = flags & 16, .count = count, .foreign = 40,
                  .usage = {vertices[v], params[p], 1 << 20, 10 << 20},
                  .streams = {buffers, buffers + 1, buffers + 2},
               };
               const struct pectin_selected expected = reference_streams(room);
               const struct pectin_selected streams = pectin_select_streams(room.streams, room.usage, 240, 1024);
               assert(streams.vertex == expected.vertex && streams.params == expected.params);
               assert(streams.param_offset == expected.param_offset);
               const struct pectin_conversion conversion = pectin_conversion(&room, room.active ? bos : NULL);
               assert(conversion.key == (reference_conversion(room, bos) ? 1ull << 60 : 0));
               if (conversion.key) {
                  assert(conversion.streams.vertex == expected.vertex && conversion.streams.params == expected.params);
                  assert(conversion.streams.param_offset == expected.param_offset);
               }
            }
         }
      }
   }
}

int main(void)
{
   pairing();
   presentation();
   conversion();
   puts("PASS display pair lifetime, copy and conversion plans, stream admission and accounting");
   return 0;
}
