/* Check arithmetic from air2nir.c before Mesa optimization can hide differences. */
#include "air_lower.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_format_convert.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "air_lower_reference.inc"

enum operation { SHIFT, COUNT, HYPERBOLIC, PACK, FCMP, ICMP };

struct probe {
   enum operation op;
   unsigned bits, width, variant;
   const char *format;
};

static struct blob
build(struct probe p, uint32_t flags, bool rust)
{
   static const nir_shader_compiler_options options = {0};
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, &options, "air_lower");
   b.fp_math_ctrl = flags;
   nir_def *x = nir_undef(&b, p.width, p.bits);
   nir_def *y = nir_undef(&b, p.width, p.bits);
   nir_def *r = NULL;
   switch (p.op) {
   case SHIFT:
      r = rust ? mf_air_shift_count(&b, x) : shift_count(&b, x);
      break;
   case COUNT:
      r = rust ? mf_air_bit_op(&b, x, p.variant) : air_bit_op(&b, x, p.variant);
      break;
   case HYPERBOLIC:
      r = rust ? mf_air_hyperbolic(&b, x, p.variant) : hyperbolic(&b, x, p.variant);
      break;
   case PACK:
      r = rust ? mf_air_pack(&b, p.format, x) : emit_pack(&b, p.format, x);
      break;
   case FCMP:
      r = rust ? mf_air_fcmp(&b, p.variant, x, y) : fcmp(&b, p.variant, x, y);
      break;
   case ICMP:
      r = rust ? mf_air_icmp(&b, p.variant, x, y) : icmp(&b, p.variant, x, y);
      break;
   }
   if (b.fp_math_ctrl != flags) {
      fprintf(stderr, "operation %u changed caller FP flags\n", p.op);
      exit(1);
   }
   /* Include the return value in the serialized graph, even for no-op shifts. */
   if (r)
      nir_inot(&b, r);
   nir_validate_shader(b.shader, "air_lower");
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
   static const uint32_t flags[] = { nir_fp_fast_math, nir_fp_preserve_nan | nir_fp_preserve_inf };
   for (unsigned i = 0; i < ARRAY_SIZE(flags); i++) {
      struct blob c = build(p, flags[i], false);
      struct blob rust = build(p, flags[i], true);
      if (c.out_of_memory || rust.out_of_memory || !c.size || c.size != rust.size ||
          memcmp(c.data, rust.data, c.size)) {
         fprintf(stderr, "operation %u %ux%u variant %u %s FP flags %x NIR mismatch (%zu vs %zu bytes)\n",
                 p.op, p.width, p.bits, p.variant, p.format ? p.format : "", flags[i], c.size, rust.size);
         exit(1);
      }
      blob_finish(&c);
      blob_finish(&rust);
      comparisons++;
   }
}

int main(void)
{
   glsl_type_singleton_init_or_ref();
   static const unsigned widths[] = {1, 2, 3, 4, 8, 16};
   static const unsigned bits[] = {1, 8, 16, 32, 64};
   for (unsigned i = 0; i < ARRAY_SIZE(widths); i++) {
      unsigned width = widths[i];
      for (unsigned j = 0; j < ARRAY_SIZE(bits); j++) {
         unsigned size = bits[j];
         for (unsigned p = LLVMIntEQ; p <= LLVMIntSLE; p++)
            compare((struct probe){ICMP, size, width, p});
         if (size == 1)
            continue;
         compare((struct probe){SHIFT, size, width});
         for (unsigned op = AIR_CTZ; op <= AIR_POPCOUNT; op++)
            compare((struct probe){COUNT, size, width, op});
         if (size != 16 && size != 32)
            continue;
         for (unsigned p = LLVMRealPredicateFalse; p <= LLVMRealPredicateTrue; p++)
            compare((struct probe){FCMP, size, width, p});
         compare((struct probe){HYPERBOLIC, size, width, 's'});
         compare((struct probe){HYPERBOLIC, size, width, 'c'});
         compare((struct probe){HYPERBOLIC, size, width, 't'});
      }
   }
   compare((struct probe){ICMP, 32, 1, 42});
   compare((struct probe){FCMP, 32, 1, 16});

   static const struct { const char *name; unsigned width; } formats[] = {
      {"air.pack.snorm2x16.", 2}, {"air.unpack.snorm2x16.", 1},
      {"air.pack.unorm2x16.", 2}, {"air.unpack.unorm2x16.", 1},
      {"air.pack.unorm.rgb10a2.", 4}, {"air.unpack.unorm.rgb10a2.", 1},
      {"air.pack.unorm4x8.srgb.", 4}, {"air.unpack.unorm4x8.srgb.", 1},
      {"air.unpack.unorm.rgb565.", 1},
      {"air.pack.unknown.", 4}, {"air.unpack.unknown.", 1},
   };
   for (unsigned i = 0; i < ARRAY_SIZE(formats); i++)
      for (unsigned size = 16; size <= 32; size *= 2)
         compare((struct probe){PACK, size, formats[i].width, .format = formats[i].name});
   glsl_type_singleton_decref();
   printf("PASS %u AIR arithmetic NIR comparisons\n", comparisons);
   return 0;
}
