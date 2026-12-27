/* Compare the compositor's fragment builders before NIR optimization. */
#include "mfws.c"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"

#define color_program reference_color_program
#include "color_reference.inc"
#undef color_program

#define fetch reference_fetch
#define fetch_zero reference_fetch_zero
#define cs_bilinear reference_cs_bilinear
#define sample reference_sample
#define blur_sample reference_blur_sample
#define tlb_dst reference_tlb_dst
#define vblur_box reference_vblur_box
#include "texture_reference.inc"
#undef fetch
#undef fetch_zero
#undef cs_bilinear
#undef sample
#undef blur_sample
#undef tlb_dst
#undef vblur_box

enum operation {
   PROGRAM, COPY, MATRIX, TEXTURE, ROUND, BLEND,
   FETCH, FETCH_ZERO, BILINEAR, SAMPLE, BLUR, TILE, BOX,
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

int
main(void)
{
   glsl_type_singleton_init_or_ref();
   compare((struct probe){PROGRAM, 0});
   for (unsigned op = 1; op < 32; op++)
      if (mfws_cprog_ok(op))
         for (unsigned i = 0; i < MFWS_CPROG_OPS; i++)
            programs(op << (5 * i));
   programs(5u | (1u << 5) | (6u << 10));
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
   glsl_type_singleton_decref();
   return 0;
}
