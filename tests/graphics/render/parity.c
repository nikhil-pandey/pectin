/* Compare Metal state with mfcs.c using V3D's draw records and Mesa's
 * actual pipe_blendfactor and pipe_blend_func definitions. */
#include "graphics/compiler/mfcs_render.h"
#include "mesa_blend.h"
#include <assert.h>
#include <string.h>

#include "reference.inc"

static unsigned bindings, colors, primitives;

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
   for (unsigned mode = 0; mode < 32; mode++) {
      struct pectin_vertex_binding binding = {0};
      int slots[5] = {-1, -1, -1, -1, -1};
      for (unsigned i = 0; i < sizeof(buffers); i++) {
         uint8_t buffer = buffers[i];
         const struct mfrp_vertex_layout layout = {
            .stride = mode & 4 ? MFRP_STRIDE_DYNAMIC : 12 * buffer,
            .step_function = mode & 3,
            .step_rate = mode & 8 ? 0 : mode & 16 ? UINT32_MAX : 7,
         };
         uint32_t dynamic_stride = 512 + buffer;
         binding = pectin_render_binding(binding, buffer, layout, dynamic_stride);
         int slot = -1;
         for (int k = 0; k < 5; k++)
            if (slots[k] == buffer || slots[k] < 0) {
               slot = k;
               break;
            }
         assert(binding.slot == (uint8_t)slot);
         bindings++;
         if (slot < 0)
            break;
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
check_stencil(void)
{
   for (unsigned i = 0; i <= UINT8_MAX; i++) {
      const struct mfrp_stencil_face f = {i & 7, i, i ^ 1, 255 - i, i + 1, i + 2};
      const uint32_t ref = 0x12345600 + i;
      struct mf_stencil_face face = pectin_render_stencil(f, ref);
      const struct mf_stencil_face expected = {
         f.compare, rp_stencil_op(f.fail), rp_stencil_op(f.depth_fail), rp_stencil_op(f.pass),
         f.read_mask, f.write_mask, (uint8_t)ref,
      };
      assert(!memcmp(&face, &expected, sizeof(face)));
   }
}

int
main(void)
{
   check_vertex();
   check_blend();
   check_primitives();
   check_stencil();
   printf("Matched 256 vertex formats, %u bindings, %u color records, %u primitive cases and 256 stencil faces\n",
          bindings, colors, primitives);
   return 0;
}
