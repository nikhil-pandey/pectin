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

int mfws_cprog_ok(uint32_t program);
nir_def *pectin_color_opcodes(struct pectin_color_builder, nir_def *rgb, uint32_t program, uint32_t block);
nir_def *pectin_color_program(struct pectin_color_builder, nir_def *rgba, uint32_t program, uint32_t block,
                              bool premultiplied, bool clamp);
nir_def *pectin_color_vcm(struct pectin_color_builder, uint32_t offset, nir_def *rgba, nir_def *scale, bool clamp);
nir_def *pectin_color_texfn(struct pectin_color_builder, unsigned tf, nir_def *rgba, nir_def *t, nir_def *other);
nir_def *pectin_color_round(struct pectin_color_builder, nir_def *rgba);
nir_def *pectin_color_blend(struct pectin_color_builder, unsigned sb, nir_def *src, nir_def *dst, bool raw);

nir_def *pectin_texture_fetch(struct pectin_color_builder, unsigned slot, int format, nir_def *x, nir_def *y,
                              nir_def *w, nir_def *h, nir_def *pitch, bool zero);
nir_def *pectin_texture_bilinear(struct pectin_color_builder, unsigned slot, int format, nir_def *s, nir_def *t,
                                 nir_def *w, nir_def *h, nir_def *pitch);
nir_def *pectin_texture_sample(struct pectin_color_builder, unsigned slot, int format, nir_def *uv, bool linear,
                               bool ycc_texels, bool next);
nir_def *pectin_texture_blur(struct pectin_color_builder, nir_def *uv);
nir_def *pectin_texture_dst(struct pectin_color_builder, bool xr, bool f16, bool xr2p, bool xr1p, bool raw);
nir_def *pectin_texture_box(struct pectin_color_builder, nir_def *u, nir_def *v, nir_def *radius);

void pectin_build_vertex(struct pectin_color_builder);
void pectin_build_fragment(struct pectin_color_builder, uint64_t key, const uint32_t programs[31]);
nir_def *pectin_fragment_stages(struct pectin_color_builder, uint64_t key, uint32_t program0, uint32_t program1,
                                nir_def *color, nir_def *uv0, nir_def *uv1, nir_def *one, nir_def *alpha, nir_def *dst);

static inline nir_shader *
build_vs(void)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(&g_dev), "mfws_vs");
   pectin_build_vertex(color_builder(&b));
   return b.shader;
}

static inline nir_shader *
build_fs(uint64_t key)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_fs");
   pectin_build_fragment(color_builder(&b), key, g_cprogs);
   return b.shader;
}

#include "shader_reference.inc"

/* Exercise the individual Rust builders with the same arguments as C. */
static nir_def *
fetch(nir_builder *b, unsigned t, unsigned fmt, nir_def *x, nir_def *y, nir_def *w, nir_def *h, nir_def *pitch)
{
   return pectin_texture_fetch(color_builder(b), t, fmt, x, y, w, h, pitch, false);
}

static nir_def *
fetch_zero(nir_builder *b, unsigned t, unsigned fmt, nir_def *x, nir_def *y, nir_def *w, nir_def *h, nir_def *pitch)
{
   return pectin_texture_fetch(color_builder(b), t, fmt, x, y, w, h, pitch, true);
}

static nir_def *
cs_bilinear(nir_builder *b, unsigned t, unsigned fmt, nir_def *s, nir_def *tt, nir_def *w, nir_def *h, nir_def *pitch)
{
   return pectin_texture_bilinear(color_builder(b), t, fmt, s, tt, w, h, pitch);
}

static nir_def *
sample(nir_builder *b, unsigned t, unsigned fmt, bool linear, nir_def *uv)
{
   return pectin_texture_sample(color_builder(b), t, fmt, uv, linear, g_ycc_texels, g_next[t]);
}

static nir_def *
blur_sample(nir_builder *b, uint64_t key, nir_def *uv)
{
   if (!KEY_BLUR_TMU(key))
      return sample(b, 0, KEY_FMT(key, 0), KEY_LIN(key, 0), uv);
   return pectin_texture_blur(color_builder(b), uv);
}

static nir_def *
fragment_stages(nir_builder *b, uint64_t key, nir_def *col, nir_def *uv0, nir_def *uv1, nir_def *one, nir_def *ma,
                nir_def *dst)
{
   const unsigned first = KEY_CPROG(key, 0), second = KEY_CPROG(key, 1);
   return pectin_fragment_stages(color_builder(b), key, first ? g_cprogs[first - 1] : 0,
                                 second ? g_cprogs[second - 1] : 0, col, uv0, uv1, one, ma, dst);
}

static nir_def *
tlb_dst(nir_builder *b, bool xr10, bool f16, bool xr2p, bool xr1p, bool raw_out)
{
   return pectin_texture_dst(color_builder(b), xr10, f16, xr2p, xr1p, raw_out);
}

static nir_def *
vblur_box(nir_builder *b, nir_def *u, nir_def *v, nir_def *r)
{
   return pectin_texture_box(color_builder(b), u, v, r);
}

static nir_def *
color_program(nir_builder *b, uint64_t key, unsigned s, nir_def *t)
{
   const unsigned id = KEY_CPROG(key, s);
   if (!id)
      return t;
   const unsigned block = PARAM_STRIDE * (s && KEY_CPROG(key, 0) ? 2 : 1);
   const bool premultiplied = !mfws_fmt_is_ycc((int)KEY_FMT(key, s)) && KEY_IN(key, s) != MFWS_IN_XRG;
   return pectin_color_program(color_builder(b), t, g_cprogs[id - 1], block, premultiplied, KEY_CCLAMP(key, s));
}

enum operation {
   PROGRAM, COPY, MATRIX, TEXTURE, ROUND, BLEND,
   FETCH, FETCH_ZERO, BILINEAR, SAMPLE, BLUR, TILE, BOX, STAGES,
};
struct probe {
   enum operation operation;
   uint32_t value;
   uint64_t key;
   unsigned stage;
   bool raw;
};

static struct blob
build(struct probe p, bool rust)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_color");
   nir_def *src = nir_undef(&b, 4, 32);
   nir_def *dst = nir_undef(&b, 4, 32);
   nir_def *scale = nir_undef(&b, 1, 32);
   nir_def *result;
   switch (p.operation) {
   case PROGRAM:
      g_cprogs[0] = p.value;
      result = (rust ? color_program : reference_color_program)(&b, p.key, p.stage, src);
      break;
   case COPY: {
      nir_def *rgb = nir_channels(&b, src, 7);
      if (rust) {
         rgb = pectin_color_opcodes(color_builder(&b), rgb, p.value, PARAM_STRIDE);
      } else {
         for (int k = 0; k < MFWS_CPROG_OPS; k++)
            rgb = color_opcode(&b, (p.value >> (5 * k)) & 31u, rgb, (int)PARAM_STRIDE + k * 7 * 16);
      }
      result = with_alpha(&b, rgb, nir_imm_float(&b, 1.0f));
      break;
   }
   case MATRIX:
      result = rust ? pectin_color_vcm(color_builder(&b), POFF(vcm), src, scale, true)
                    : vcm(&b, POFF(vcm), src, scale, true);
      break;
   case TEXTURE: {
      nir_def *other = p.value == MFWS_TF_MIX ? dst : NULL;
      result = rust ? pectin_color_texfn(color_builder(&b), p.value, src, scale, other)
                    : texfn(&b, p.value, src, scale, other);
      break;
   }
   case ROUND:
      result = rust ? pectin_color_round(color_builder(&b), src) : round_rgba(&b, src);
      break;
   case BLEND:
      result = rust ? pectin_color_blend(color_builder(&b), p.value, src, dst, p.raw)
                    : shader_blend(&b, p.value, src, dst, p.raw);
      break;
   case FETCH:
   case FETCH_ZERO:
   case BILINEAR: {
      nir_def *x = nir_undef(&b, 1, 32);
      nir_def *y = nir_undef(&b, 1, 32);
      nir_def *w = nir_undef(&b, 1, 32);
      nir_def *h = nir_undef(&b, 1, 32);
      nir_def *pitch = nir_undef(&b, 1, 32);
      __typeof__(fetch) *read = rust ? fetch : reference_fetch;
      if (p.operation == FETCH_ZERO)
         read = rust ? fetch_zero : reference_fetch_zero;
      if (p.operation == BILINEAR)
         read = rust ? cs_bilinear : reference_cs_bilinear;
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
         result = (rust ? sample : reference_sample)(&b, p.stage, p.value, KEY_LIN(p.key, p.stage), uv);
      else
         result = (rust ? blur_sample : reference_blur_sample)(&b, p.key, uv);
      break;
   }
   case TILE:
      result = (rust ? tlb_dst : reference_tlb_dst)(&b, KEY_XR10(p.key), KEY_F16(p.key),
                                                   KEY_XR2P(p.key), KEY_XR1P(p.key), p.raw);
      break;
   case BOX: {
      nir_def *u = nir_undef(&b, 1, 32), *v = nir_undef(&b, 1, 32);
      result = (rust ? vblur_box : reference_vblur_box)(&b, u, v, scale);
      break;
   }
   case STAGES: {
      nir_def *uv0 = nir_undef(&b, 2, 32), *uv1 = nir_undef(&b, 2, 32);
      nir_def *one = nir_imm_float(&b, 1.0f);
      g_ycc_texels = KEY_YCC_TEXELS(p.key);
      g_next[0] = KEY_NEXT(p.key, 0);
      g_next[1] = KEY_NEXT(p.key, 1);
      g_cprogs[0] = 5u | (1u << 5) | (6u << 10);
      g_cprogs[1] = 15u | (1u << 5) | (17u << 10) | (20u << 15) | (1u << 20) | (16u << 25);
      result = (rust ? fragment_stages : reference_fragment_stages)(
         &b, p.key, src, uv0, uv1, one, scale, key_reads_dst(p.key) ? dst : NULL);
      break;
   }
   }
   nir_variable *out = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "color");
   out->data.location = FRAG_RESULT_DATA0;
   nir_store_var(&b, out, result, 0xf);
   nir_validate_shader(b.shader, "compositor color");
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

static unsigned cases;

static void
compare(struct probe p)
{
   struct blob c = build(p, false);
   struct blob rust = build(p, true);
   if (c.out_of_memory || rust.out_of_memory || !c.size || c.size != rust.size || memcmp(c.data, rust.data, c.size)) {
      fprintf(stderr, "compositor NIR mismatch op=%u value=%x key=%llx stage=%u raw=%d\n", p.operation, p.value,
              (unsigned long long)p.key, p.stage, p.raw);
      exit(1);
   }
   blob_finish(&c);
   blob_finish(&rust);
   cases++;
}

static void
programs(uint32_t program)
{
   compare((struct probe){COPY, program});
   /* Stage 1 can read either block depending on the presence of a stage 0 program. */
   for (unsigned slot = 0; slot < 3; slot++) {
      unsigned stage = slot != 0;
      uint64_t id = (1ull << (stage ? 52 : 47)) | ((uint64_t)(slot == 2) << 47);
      for (unsigned kind = 0; kind < 3; kind++) {
         uint64_t fmt = kind == 1 ? MFWS_FMT_YCC422 : MFWS_FMT_BGRA8;
         uint64_t in = kind == 2 ? MFWS_IN_XRG : MFWS_IN_TEX;
         uint64_t key = id | (fmt << (stage ? 20 : 15)) | (in << (stage ? 10 : 5));
         for (uint64_t clamp = 0; clamp < 2; clamp++)
            compare((struct probe){PROGRAM, program, key | (clamp << (57 + stage)), stage});
      }
   }
}

static void
textures(void)
{
   for (unsigned t = 0; t < 2; t++) {
      for (unsigned fmt = MFWS_FMT_BGRA8; fmt <= MFWS_FMT_X420; fmt++) {
         compare((struct probe){FETCH, fmt, .stage = t});
         compare((struct probe){FETCH_ZERO, fmt, .stage = t});
         compare((struct probe){BILINEAR, fmt, .stage = t});
         for (uint64_t flags = 0; flags < 8; flags++) {
            uint64_t linear = (flags & 1) << (t ? 24 : 19);
            uint64_t next = ((flags >> 1) & 1) << (61 + t);
            uint64_t texels = (flags >> 2) << 59;
            compare((struct probe){SAMPLE, fmt, linear | next | texels, t});
         }
      }
   }
   compare((struct probe){BLUR, .key = 1ull << 19});
   compare((struct probe){BLUR, .key = 1ull << 46});
   compare((struct probe){BOX});
   const uint64_t xr = 1ull << 26;
   const uint64_t targets[] = {0, 1ull << 40, xr, xr | (1ull << 41), xr | (1ull << 42)};
   for (unsigned i = 0; i < sizeof(targets) / sizeof(targets[0]); i++) {
      compare((struct probe){TILE, .key = targets[i]});
      compare((struct probe){TILE, .key = targets[i], .raw = true});
   }
}

static void
fragments(void)
{
   const uint64_t mix = MFWS_OP_IMG | ((uint64_t)MFWS_TF_MIX << 31);
   const uint64_t programs = (1ull << 47) | (2ull << 52) | (3ull << 57);
   const uint64_t formats[] = {MFWS_FMT_BGRA8, MFWS_FMT_RG8, MFWS_FMT_YCC422, MFWS_FMT_YCC_2P};
   /* Exercise every stage input in both positions, including RG8 alpha swizzles,
    * program block selection, and the two sets of shape parameters. */
   for (unsigned slot = 0; slot < 2; slot++) {
      for (uint64_t in = 0; in < MFWS_IN_COUNT; in++) {
         for (unsigned i = 0; i < sizeof(formats) / sizeof(formats[0]); i++) {
            uint64_t key = mix | (in << (slot ? 10 : 5)) | (formats[i] << (slot ? 20 : 15));
            compare((struct probe){STAGES, .key = key});
            key |= (1ull << (slot ? 24 : 19)) | (1ull << (61 + slot)) | (1ull << 59);
            compare((struct probe){STAGES, .key = key | programs});
         }
      }
   }
   for (uint64_t op = MFWS_OP_COLOR; op <= MFWS_OP_S1A; op++) {
      if (op == MFWS_OP_GLASS)
         continue;
      uint64_t key = op | ((uint64_t)MFWS_IN_XRG << 5) | ((uint64_t)MFWS_IN_RRG << 10);
      compare((struct probe){STAGES, .key = key});
      compare((struct probe){STAGES, .key = key | ((uint64_t)SB_ADC << 27) | programs});
   }
   for (uint64_t tf = MFWS_TF_NONE; tf <= MFWS_TF_CM4; tf++)
      compare((struct probe){STAGES, .key = MFWS_OP_IMG | (tf << 31) | (2ull << 52)});
   const uint64_t inputs[] = {MFWS_IN_TEX, MFWS_IN_RSD, MFWS_IN_REF, MFWS_IN_DFR, MFWS_IN_DFA};
   for (uint64_t op = MFWS_OP_SDF_OUT; op <= MFWS_OP_SDF_DKF; op++) {
      for (unsigned i = 0; i < sizeof(inputs) / sizeof(inputs[0]); i++) {
         uint64_t key = op | (inputs[i] << 5);
         compare((struct probe){STAGES, .key = key});
         compare((struct probe){STAGES, .key = key | ((uint64_t)MFWS_FMT_RGBA16F_RAW << 15) | (1ull << 19)});
      }
   }
}

static void
compare_shader(nir_shader *c, nir_shader *rust, uint64_t key)
{
   nir_validate_shader(c, "reference compositor shader");
   nir_validate_shader(rust, "Rust compositor shader");
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, c, false);
   nir_serialize(&b, rust, false);
   if (a.out_of_memory || b.out_of_memory || !a.size || a.size != b.size || memcmp(a.data, b.data, a.size)) {
      fprintf(stderr, "complete compositor NIR mismatch key=%llx\n", (unsigned long long)key);
      exit(1);
   }
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(c);
   ralloc_free(rust);
   cases++;
}

static void
shader(uint64_t key)
{
   compare_shader(reference_build_fs(key), build_fs(key), key);
}

static void
shaders(void)
{
   g_cprogs[0] = 5u | (1u << 5) | (6u << 10);
   g_cprogs[1] = 15u | (1u << 5) | (17u << 10) | (20u << 15) | (1u << 20) | (16u << 25);
   shader(KEY_ONEPASS);
   /* Shader output types, unbounded half-float, write masks and every blend. */
   const uint64_t xr = 1ull << 26, f16 = 1ull << 40;
   const uint64_t targets[] = {0, f16, f16 | (1ull << 44), xr, xr | (1ull << 41), xr | (1ull << 42)};
   for (unsigned i = 0; i < sizeof(targets) / sizeof(targets[0]); i++) {
      for (uint64_t sb = SB_HW; sb <= SB_ADC; sb++) {
         uint64_t key = targets[i] | (sb << 27);
         shader(key | MFWS_OP_COLOR);
         shader(key | MFWS_OP_IMG | ((uint64_t)MFWS_IN_DST << 5));
         shader(key | MFWS_OP_COPY_CLAMP | (2ull << 47));
      }
   }
   for (uint64_t op = MFWS_OP_COLOR; op < MFWS_OP_COUNT; op++) {
      shader(op);
      shader(op | f16 | ((uint64_t)MFWS_IN_RSD << 5) | ((uint64_t)MFWS_IN_DST << 10));
   }
   shader(MFWS_OP_IMG | ((uint64_t)MFWS_TF_MIX << 31) | ((uint64_t)MFWS_IN_DST << 10));
   /* Each effect uses its own interpretation of the three low extra bits. */
   for (uint64_t extra = 0; extra < 8; extra++) {
      uint64_t key = f16 | (extra << 35) | ((uint64_t)MFWS_FMT_RGBA16F_RAW << 15) | (1ull << 19);
      shader(key | MFWS_OP_BLUR);
      shader(key | MFWS_OP_BLUR | (1ull << 46));
      shader(key | MFWS_OP_GLASS_TEX | ((uint64_t)MFWS_FMT_RGBA16F_RAW << 20));
      shader(key | MFWS_OP_COPY_CLAMP);
      shader(key | MFWS_OP_CS_CAP_DS);
      shader(key | MFWS_OP_CS_BLUR);
      shader(key | MFWS_OP_HDR_BACKDROP_QUARTER);
      uint64_t variable = MFWS_OP_VBLUR | (extra << 35) | ((uint64_t)MFWS_FMT_RGBA32F << 15);
      shader(variable);
      shader(variable | ((uint64_t)MFWS_IN_WHT << 10));
   }
}

int
main(void)
{
   glsl_type_singleton_init_or_ref();
   compare((struct probe){PROGRAM, 0});
   /* Keep the opcode set independent of the Rust selector, including in release builds. */
   for (unsigned op = 0; op < 32; op++) {
      const bool supported = op <= 6 || (op >= 13 && op <= 17) || op == 20 || op == MFWS_CP_TONE;
      for (unsigned i = 0; i < MFWS_CPROG_OPS; i++) {
         const uint32_t program = op << (5 * i);
         if (mfws_cprog_ok(program) != supported) {
            fprintf(stderr, "unexpected color opcode selection for %u at slot %u\n", op, i);
            return 1;
         }
         if (op && supported)
            programs(program);
      }
   }
   programs(5u | (1u << 5) | (6u << 10));
   programs(MFWS_CP_TONE | (5u << 5) | (1u << 10) | (6u << 15));
   programs(MFWS_CP_TONE | (5u << 5) | (1u << 10) | (16u << 15));
   programs(15u | (1u << 5) | (17u << 10) | (20u << 15) | (1u << 20) | (16u << 25));
   compare((struct probe){MATRIX});
   compare((struct probe){ROUND});
   for (unsigned tf = MFWS_TF_NONE; tf <= MFWS_TF_CM4; tf++)
      compare((struct probe){TEXTURE, tf});
   for (unsigned sb = SB_HW; sb <= SB_ADC; sb++) {
      compare((struct probe){BLEND, sb});
      compare((struct probe){BLEND, sb, .raw = true});
   }
   printf("PASS %u compositor color NIR comparisons\n", cases);
   cases = 0;
   textures();
   printf("PASS %u compositor texture NIR comparisons\n", cases);
   cases = 0;
   fragments();
   printf("PASS %u compositor fragment NIR comparisons\n", cases);
   cases = 0;
   compare_shader(reference_build_vs(), build_vs(), 0);
   printf("PASS compositor vertex shader NIR comparison\n");
   cases = 0;
   shaders();
   printf("PASS %u complete compositor shader NIR comparisons\n", cases);
   glsl_type_singleton_decref();
   return 0;
}
