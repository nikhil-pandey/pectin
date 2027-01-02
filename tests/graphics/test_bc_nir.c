/* Compare serialized NIR with the independent BC1-5 reference using real Mesa. */
#include "air_bc.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"
#include <stdio.h>
#include <string.h>

extern __typeof__(mf_bc_texel) pectin_bc_reference;

static struct blob
build(__typeof__(mf_bc_texel) *decode, unsigned kind, bool snorm, unsigned texel)
{
   static const nir_shader_compiler_options options = {0};
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, &options, "block");
   nir_def *words[4];
   for (unsigned i = 0; i < 4; ++i)
      words[i] = nir_imm_int(&b, (int)(0xa960314fu + i * 0x200601u));
   nir_def *block = nir_vec(&b, words, (kind == 1 || kind == 4) ? 2 : 4);
   nir_def *x = nir_imm_int(&b, texel % 4);
   nir_def *y = nir_imm_int(&b, texel / 4);
   nir_def *rgba = decode(&b, kind, snorm, block, x, y);
   nir_variable *color = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "color");
   color->data.location = FRAG_RESULT_DATA0;
   nir_store_var(&b, color, rgba, 0xf);
   nir_validate_shader(b.shader, "BC texel");
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

int main(void)
{
   glsl_type_singleton_init_or_ref();
   unsigned cases = 0;
   for (unsigned kind = 1; kind <= 5; ++kind) {
      for (unsigned sign = 0; sign <= (kind >= 4); ++sign) {
         for (unsigned texel = 0; texel < 16; ++texel) {
            struct blob reference = build(pectin_bc_reference, kind, sign, texel);
            struct blob rust = build(mf_bc_texel, kind, sign, texel);
            if (reference.out_of_memory || rust.out_of_memory || !reference.size || reference.size != rust.size ||
                memcmp(reference.data, rust.data, reference.size)) {
               fprintf(stderr, "BC%u signed=%u texel=%u NIR mismatch\n", kind, sign, texel);
               return 1;
            }
            blob_finish(&reference);
            blob_finish(&rust);
            cases++;
         }
      }
   }
   glsl_type_singleton_decref();
   printf("PASS %u BC texel NIR comparisons\n", cases);
   return 0;
}
