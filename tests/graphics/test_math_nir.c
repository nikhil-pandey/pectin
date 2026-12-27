/* Compare the instruction stream and results emitted by both AIR math builders. */
#include "air_math.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define mf_air_math reference_math
#define mf_air_precise_math reference_precise
#define mf_air_int_sat reference_int_sat
#define mf_air_float_to_int reference_float_to_int
#define mf_air_round_half reference_round_half
#define mf_air_gamma_sign reference_gamma_sign
#define mf_air_remainder reference_remainder
#define mf_if_begin reference_if_begin
#define mf_if_end reference_if_end
#define mf_loop_begin reference_loop_begin
#define mf_loop_break_if reference_loop_break_if
#define mf_loop_end reference_loop_end
#include "../../graphics/compiler/air_math.c"
#undef mf_air_math
#undef mf_air_precise_math
#undef mf_air_int_sat
#undef mf_air_float_to_int
#undef mf_air_round_half
#undef mf_air_gamma_sign
#undef mf_air_remainder
#undef mf_if_begin
#undef mf_if_end
#undef mf_loop_begin
#undef mf_loop_break_if
#undef mf_loop_end

struct probe {
   const char *op;
   unsigned count, bits, width;
   bool precise, is_signed, unstructured;
   unsigned to;
   bool to_signed;
   char round;
};

static struct blob
build(struct probe p, bool rust)
{
   static const nir_shader_compiler_options options = {0};
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, &options, "math");
   b.impl->structured = !p.unstructured;
   const uint32_t flags = b.fp_math_ctrl;
   nir_def *a[4];
   for (unsigned i = 0; i < p.count; i++) {
      bool exponent = i == 1 && (!strcmp(p.op, "rootn") || !strcmp(p.op, "pown"));
      a[i] = nir_undef(&b, p.width, exponent ? 32 : p.bits);
   }
   nir_def *r, *q = NULL;
   if (!strcmp(p.op, "int_sat")) {
      r = (rust ? mf_air_int_sat : reference_int_sat)(&b, a[0], p.is_signed, p.to_signed, p.to);
   } else if (!strcmp(p.op, "float_to_int")) {
      r = (rust ? mf_air_float_to_int : reference_float_to_int)(&b, a[0], p.round, p.to_signed, p.to);
   } else if (!strcmp(p.op, "round_half")) {
      r = (rust ? mf_air_round_half : reference_round_half)(&b, a[0], p.round);
   } else if (!strcmp(p.op, "gamma_sign")) {
      r = (rust ? mf_air_gamma_sign : reference_gamma_sign)(&b, a[0]);
   } else if (!strcmp(p.op, "remquo")) {
      r = (rust ? mf_air_remainder : reference_remainder)(&b, a[0], a[1], &q);
   } else if (!strcmp(p.op, "control")) {
      /* Exercise the public control-flow ABI directly, including the loop returned by value. */
      nir_def *cond = nir_ilt_imm(&b, a[0], 0);
      nir_block *join = (rust ? mf_if_begin : reference_if_begin)(&b, cond);
      struct mf_loop loop = (rust ? mf_loop_begin : reference_loop_begin)(&b);
      (rust ? mf_loop_break_if : reference_loop_break_if)(&b, &loop, cond);
      nir_ineg(&b, a[0]);
      (rust ? mf_loop_end : reference_loop_end)(&b, &loop);
      (rust ? mf_if_end : reference_if_end)(&b, join);
      r = a[0];
   } else if (p.precise) {
      r = (rust ? mf_air_precise_math : reference_precise)(&b, p.op, a, p.count);
   } else {
      r = (rust ? mf_air_math : reference_math)(&b, p.op, a, p.count, p.is_signed);
   }
   if (flags != b.fp_math_ctrl) {
      fprintf(stderr, "%s changed caller FP flags\n", p.op);
      exit(1);
   }
   /* Make the returned definitions visible in the serialization, including
    * lookup failures which may have emitted conversions before returning NULL. */
   if (r)
      nir_ineg(&b, r);
   if (q)
      nir_ineg(&b, q);
   if (p.unstructured) {
      /* Mesa cannot serialize gotos. Follow air2nir.c's multi-block path. */
      nir_goto(&b, b.impl->end_block);
      nir_lower_goto_ifs(b.shader);
      nir_lower_vars_to_ssa(b.shader);
   }
   nir_validate_shader(b.shader, p.op);
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

static unsigned comparisons;

static void
compare(struct probe p)
{
   struct blob c = build(p, false);
   struct blob rust = build(p, true);
   if (c.out_of_memory || rust.out_of_memory || !c.size || c.size != rust.size ||
       memcmp(c.data, rust.data, c.size)) {
      fprintf(stderr, "%s(%u) %ux%u signed=%u precise=%u unstructured=%u to=%u signed=%u round=%c "
              "NIR mismatch (%zu vs %zu bytes)\n", p.op, p.count, p.width, p.bits, p.is_signed,
              p.precise, p.unstructured, p.to, p.to_signed, p.round ? p.round : '-', c.size, rust.size);
      exit(1);
   }
   blob_finish(&c);
   blob_finish(&rust);
   comparisons++;
}

int main(void)
{
   static const struct {
      const char *name;
      unsigned count;
   } integer[] = {
      {"abs", 1}, {"abs_diff", 2}, {"add_sat", 2}, {"sub_sat", 2}, {"hadd", 2}, {"rhadd", 2},
      {"mul_hi", 2}, {"mad_hi", 3}, {"mad_sat", 3},
   }, floating[] = {
      {"acosh", 1}, {"asinh", 1}, {"cbrt", 1}, {"erf", 1}, {"erfc", 1}, {"expm1", 1}, {"log1p", 1},
      {"logb", 1}, {"lgamma", 1}, {"tgamma", 1}, {"hypot", 2}, {"mad", 3}, {"nextafter", 2},
      {"pow", 2}, {"pown", 2}, {"rootn", 2}, {"unknown", 1},
   }, precise[] = {
      {"sin", 1}, {"cos", 1}, {"tan", 1}, {"sinpi", 1}, {"cospi", 1}, {"tanpi", 1}, {"asin", 1},
      {"acos", 1}, {"asinpi", 1}, {"acospi", 1}, {"atan", 1}, {"atanpi", 1}, {"atanh", 1}, {"acosh", 1},
      {"sign", 1}, {"fract", 1}, {"atan2", 2}, {"atan2pi", 2}, {"fmod", 2}, {"remainder", 2}, {"unknown", 2},
   };
   glsl_type_singleton_init_or_ref();
   static const unsigned widths[] = {1, 2, 3, 4, 8, 16};
   for (unsigned w = 0; w < ARRAY_SIZE(widths); ++w) {
      const unsigned width = widths[w];
      for (unsigned s = 0; s < 2; ++s) {
         compare((struct probe){"mul24", 2, 32, width, .is_signed = s});
         compare((struct probe){"mad24", 3, 32, width, .is_signed = s});
         compare((struct probe){"mul24", 4, 32, width, .is_signed = s});
         compare((struct probe){"mad24", 4, 32, width, .is_signed = s});
         for (unsigned bits = 8; bits <= 64; bits *= 2) {
            for (unsigned i = 0; i < ARRAY_SIZE(integer); ++i)
               compare((struct probe){integer[i].name, integer[i].count, bits, width, .is_signed = s});
            for (unsigned to = 8; to <= 64; to *= 2)
               for (unsigned sign = 0; sign < 2; ++sign)
                  compare((struct probe){"int_sat", 1, bits, width, .is_signed = s, .to = to, .to_signed = sign});
            for (const char *round = "epnz"; *round; ++round)
               compare((struct probe){"float_to_int", 1, 32, width, .to = bits, .to_signed = s, .round = *round});
         }
      }
      for (const char *round = "epnz"; *round; ++round)
         compare((struct probe){"round_half", 1, 32, width, .round = *round});
      compare((struct probe){"gamma_sign", 1, 32, width});
      for (unsigned bits = 16; bits <= 32; bits *= 2) {
         for (unsigned i = 0; i < ARRAY_SIZE(floating); ++i)
            compare((struct probe){floating[i].name, floating[i].count, bits, width});
         for (unsigned i = 0; i < ARRAY_SIZE(precise); ++i)
            compare((struct probe){precise[i].name, precise[i].count, bits, width, .precise = true});
         compare((struct probe){"sin", 1, bits, width, .precise = true, .unstructured = true});
         compare((struct probe){"fmod", 2, bits, width, .precise = true, .unstructured = true});
      }
      compare((struct probe){"remquo", 2, 32, width});
      compare((struct probe){"remquo", 2, 32, width, .unstructured = true});
   }
   compare((struct probe){"control", 1, 32, 1});
   compare((struct probe){"control", 1, 32, 1, .unstructured = true});
   compare((struct probe){"int_sat", 1, 8, 1, .to = 1, .to_signed = true});
   compare((struct probe){"float_to_int", 1, 32, 1, .to = 1, .to_signed = true, .round = 'z'});
   compare((struct probe){"unknown", 0, 32, 1});
   compare((struct probe){"sin", 3, 32, 1, .precise = true});
   compare((struct probe){"sin", 1, 8, 1, .precise = true});
   compare((struct probe){"hypot", 2, 64, 1});
   glsl_type_singleton_decref();
   printf("PASS %u AIR math NIR comparisons\n", comparisons);
   return 0;
}
