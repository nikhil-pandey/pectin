/* Give Mesa's inline builders C entry points for crates/graphics-air/src/nir.rs. */
#include "compiler/nir/nir_builder.h"
#include <stdlib.h>

#define OP(name) nir_def *pectin_nir_bc_##name
#define ONE(name, T) OP(name)(nir_builder *b, T x) { return nir_##name(b, x); }
#define TWO(name, T, U) OP(name)(nir_builder *b, T x, U y) { return nir_##name(b, x, y); }
#define THREE(name, T, U, V) OP(name)(nir_builder *b, T x, U y, V z) { return nir_##name(b, x, y, z); }
typedef nir_def *value;

OP(imm_false)(nir_builder *b) { return nir_imm_false(b); }
ONE(imm_float, float)
THREE(imm_vec3, float, float, float)
ONE(b2f32, value)
ONE(u2f32, value)
ONE(i2f32, value)
ONE(inot, value)
TWO(fmul_imm, value, double)
TWO(iadd_imm, value, int64_t)
TWO(imul_imm, value, int64_t)
TWO(isub_imm, uint64_t, value)
TWO(iand_imm, value, uint64_t)
TWO(ieq_imm, value, uint64_t)
TWO(uge_imm, value, uint64_t)
TWO(ult_imm, value, uint64_t)
TWO(ishl_imm, value, uint32_t)
TWO(ushr_imm, value, uint32_t)
/* Mesa's assertions are disabled in production. Check vector widths before
 * indexing or writing the builder's fixed-size component arrays. */
OP(channel)(nir_builder *b, value vector, uint32_t index)
{
   if (index >= vector->num_components)
      abort();
   return nir_channel(b, vector, index);
}

OP(replicate3)(nir_builder *b, value scalar)
{
   if (scalar->num_components != 1)
      abort();
   return nir_replicate(b, scalar, 3);
}

OP(ubitfield_extract_imm)(nir_builder *b, value word, uint32_t offset, uint32_t width)
{
   if (offset >= 32 || width > 32 - offset)
      abort();
   return nir_ubitfield_extract_imm(b, word, offset, width);
}

OP(ibitfield_extract_imm)(nir_builder *b, value word, uint32_t offset, uint32_t width)
{
   if (offset >= 32 || width > 32 - offset)
      abort();
   return nir_ibitfield_extract_imm(b, word, offset, width);
}

OP(insert_alpha)(nir_builder *b, value color, value alpha)
{
   if (color->num_components != 4 || alpha->num_components != 1)
      abort();
   return nir_vector_insert_imm(b, color, alpha, 3);
}

TWO(iand, value, value)
TWO(ior, value, value)
TWO(ishl, value, value)
TWO(ushr, value, value)
TWO(uge, value, value)
TWO(ilt, value, value)
TWO(fmul, value, value)
TWO(fmax, value, value)
THREE(flrp, value, value, value)
THREE(bcsel, value, value, value)
OP(vec3)(nir_builder *b, value x, value y, value z)
{
   nir_def *channels[] = { x, y, z };
   return nir_vec(b, channels, 3);
}
OP(vec4)(nir_builder *b, value x, value y, value z, value w) { return nir_vec4(b, x, y, z, w); }
