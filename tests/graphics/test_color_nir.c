/* Compare the compositor's shader builders before NIR optimization. */
#include "mfws.h"
#include "mfv3d.h"
#include "params.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"

/* Shader construction from graphics/compositor/mfws.c at 4ccae234. These
 * Mesa builders need only the device options and the program table. */
static struct mf_device g_dev;
static uint32_t g_cprogs[31];
#define KEY_ONEPASS (1ull << 60)
#include "color_nir.h"

#include "shader_reference.inc"

enum operation {
   PROGRAM, COPY, MATRIX, TEXTURE, ROUND, BLEND,
   FETCH, FETCH_ZERO, BILINEAR, SAMPLE, BLUR, TILE, BOX, STAGES, VERTEX, FRAGMENT,
};
struct probe {
   enum operation operation;
   uint32_t value;
   uint64_t key;
   unsigned stage;
   bool raw;
};

/* Mirror color_nir/test_ffi.rs. A probe carries only the input selections.
 * The reference builds its own shader and keeps its own program table. */
_Static_assert(sizeof(enum operation) == 4 && sizeof(struct probe) == 24 && _Alignof(struct probe) == 8 &&
               offsetof(struct probe, operation) == 0 && offsetof(struct probe, value) == 4 &&
               offsetof(struct probe, key) == 8 && offsetof(struct probe, stage) == 16 &&
               offsetof(struct probe, raw) == 20, "shader probe");
_Static_assert(MFWS_CP_TONE == 31 && MFWS_IN_COUNT == 25 && MFWS_OP_COUNT == 24, "shader case limits");

static void
set_programs(void)
{
   g_cprogs[0] = 5u | (1u << 5) | (6u << 10);
   g_cprogs[1] = 15u | (1u << 5) | (17u << 10) | (20u << 15) | (1u << 20) | (16u << 25);
}

nir_shader *
pectin_color_reference(struct probe p)
{
   if (p.operation == FRAGMENT) {
      set_programs();
      return reference_build_fs(p.key);
   }
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_color");
   nir_def *src = nir_undef(&b, 4, 32);
   nir_def *dst = nir_undef(&b, 4, 32);
   nir_def *scale = nir_undef(&b, 1, 32);
   nir_def *result;
   switch (p.operation) {
   case PROGRAM:
      g_cprogs[0] = p.value;
      result = reference_color_program(&b, p.key, p.stage, src);
      break;
   case COPY: {
      nir_def *rgb = nir_channels(&b, src, 7);
      for (int k = 0; k < MFWS_CPROG_OPS; k++)
         rgb = color_opcode(&b, (p.value >> (5 * k)) & 31u, rgb, (int)PARAM_STRIDE + k * 7 * 16);
      result = with_alpha(&b, rgb, nir_imm_float(&b, 1.0f));
      break;
   }
   case MATRIX:
      result = vcm(&b, POFF(vcm), src, scale, true);
      break;
   case TEXTURE: {
      nir_def *other = p.value == MFWS_TF_MIX ? dst : NULL;
      result = texfn(&b, p.value, src, scale, other);
      break;
   }
   case ROUND:
      result = round_rgba(&b, src);
      break;
   case BLEND:
      result = shader_blend(&b, p.value, src, dst, p.raw);
      break;
   case FETCH:
   case FETCH_ZERO:
   case BILINEAR: {
      nir_def *x = nir_undef(&b, 1, 32);
      nir_def *y = nir_undef(&b, 1, 32);
      nir_def *w = nir_undef(&b, 1, 32);
      nir_def *h = nir_undef(&b, 1, 32);
      nir_def *pitch = nir_undef(&b, 1, 32);
      __typeof__(reference_fetch) *read = reference_fetch;
      if (p.operation == FETCH_ZERO)
         read = reference_fetch_zero;
      if (p.operation == BILINEAR)
         read = reference_cs_bilinear;
      result = read(&b, p.stage, p.value, x, y, w, h, pitch);
      break;
   }
   case SAMPLE:
   case BLUR: {
      nir_def *uv = nir_undef(&b, 2, 32);
      g_ycc_texels = KEY_YCC_TEXELS(p.key);
      g_next[0] = KEY_NEXT(p.key, 0);
      g_next[1] = KEY_NEXT(p.key, 1);
      if (p.operation == SAMPLE)
         result = reference_sample(&b, p.stage, p.value, KEY_LIN(p.key, p.stage), uv);
      else
         result = reference_blur_sample(&b, p.key, uv);
      break;
   }
   case TILE:
      result = reference_tlb_dst(&b, KEY_XR10(p.key), KEY_F16(p.key),
                                 KEY_XR2P(p.key), KEY_XR1P(p.key), p.raw);
      break;
   case BOX: {
      nir_def *u = nir_undef(&b, 1, 32), *v = nir_undef(&b, 1, 32);
      result = reference_vblur_box(&b, u, v, scale);
      break;
   }
   case STAGES: {
      nir_def *uv0 = nir_undef(&b, 2, 32), *uv1 = nir_undef(&b, 2, 32);
      nir_def *one = nir_imm_float(&b, 1.0f);
      g_ycc_texels = KEY_YCC_TEXELS(p.key);
      g_next[0] = KEY_NEXT(p.key, 0);
      g_next[1] = KEY_NEXT(p.key, 1);
      set_programs();
      result = reference_fragment_stages(
         &b, p.key, src, uv0, uv1, one, scale, key_reads_dst(p.key) ? dst : NULL);
      break;
   }
   default:
      abort();
   }
   nir_variable *out = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "color");
   out->data.location = FRAG_RESULT_DATA0;
   nir_store_var(&b, out, result, 0xf);
   return b.shader;
}

struct pectin_color_builder
pectin_begin_color_probe(void *storage, bool fragment, const char *name, nir_shader **root)
{
   if (!name)
      return begin_color_shader(storage, fragment, root);
   nir_builder *b = storage;
   *b = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_VERTEX,
                                       mf_nir_options(&g_dev), "%s", name);
   *root = b->shader;
   return color_builder(b);
}

/* Bind the reference's declared inputs and outputs directly to Mesa locations,
 * independently of the production color_variable role and slot lookup. */
nir_variable *
pectin_reference_io(struct pectin_color_builder builder, unsigned binding, bool input,
                    unsigned width, const char *name)
{
   static const unsigned locations[] = {
      VERT_ATTRIB_GENERIC0, VERT_ATTRIB_GENERIC1, VERT_ATTRIB_GENERIC2, VARYING_SLOT_POS,
      VARYING_SLOT_VAR0, VARYING_SLOT_VAR1,
   };
   if (binding >= sizeof(locations) / sizeof(locations[0]) || (width != 2 && width != 4))
      abort();
   nir_variable *v = nir_variable_create(builder.nir->shader, input ? nir_var_shader_in : nir_var_shader_out,
                                         width == 2 ? glsl_vec_type(2) : glsl_vec4_type(), name);
   v->data.location = locations[binding];
   return v;
}

nir_def *
pectin_color_undef(struct pectin_color_builder builder, unsigned components)
{
   return nir_undef(builder.nir, components, 32);
}

bool
pectin_compare_color_probe(nir_shader *actual, nir_shader *reference, bool complete)
{
   nir_validate_shader(reference, complete ? "reference compositor shader" : "compositor color");
   nir_validate_shader(actual, complete ? "Rust compositor shader" : "compositor color");
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, reference, false);
   nir_serialize(&b, actual, false);
   bool equal = !a.out_of_memory && !b.out_of_memory && a.size && a.size == b.size && !memcmp(a.data, b.data, a.size);
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(reference);
   ralloc_free(actual);
   return equal;
}

void
pectin_color_message(bool error, const char *message)
{
   fprintf(error ? stderr : stdout, "%s\n", message);
   if (error)
      exit(1);
}
