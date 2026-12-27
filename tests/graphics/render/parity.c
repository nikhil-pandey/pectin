/* Compare Metal state with mfcs.c using V3D's draw records and Mesa's
 * actual pipe_blendfactor and pipe_blend_func definitions. */
#include "graphics/compiler/mfcs_render.h"
#include "mesa_blend.h"
#include <assert.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "reference.inc"

static unsigned bindings, colors, primitives;

static void
copy_key(void *context, const void *part, size_t n)
{
   rp_kb_put(context, part, n);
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
      struct rp_keybuf old = {0}, key = {0};
      rp_share_key(&d, &old);
      pectin_render_share_key(&d, &key, copy_key);
      assert(!old.oom && !key.oom && key.cap == old.cap && key.n == old.n);
      assert(!memcmp(old.b, key.b, key.n));
      free(old.b);
      free(key.b);
   }
   puts("Matched 512 pipeline keys and allocation capacities");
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

int
main(void)
{
   check_pipeline_keys();
   check_specialization();
   check_coverage();
   check_vertex();
   check_blend();
   check_primitives();
   check_stencil();
   printf("Matched 256 vertex formats, %u bindings, %u color records, %u primitive cases and 256 stencil faces\n",
          bindings, colors, primitives);
   return 0;
}
