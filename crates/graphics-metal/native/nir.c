/* Mesa 26.3.2 inline builders for the fixed programs. The shader owns its
 * builder, variables and SSA definitions until the compiler consumes it.
 * Adapted from graphics/metal/shaders/recipes.hpp at fa7c578.
 * Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt. */
#include "compiler/glsl_types.h"
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"
#include "nir_options.h"

nir_builder *
pectin_fixed_begin(unsigned kind, const char *name, unsigned constants, unsigned buffers, unsigned width)
{
   static const mesa_shader_stage stages[] = { MESA_SHADER_VERTEX, MESA_SHADER_FRAGMENT, MESA_SHADER_COMPUTE };
   if (kind >= ARRAY_SIZE(stages))
      abort();
   nir_builder b = nir_builder_init_simple_shader(stages[kind], &pectin_v3d71_options, "%s", name);
   b.shader->info.num_ubos = constants;
   b.shader->info.num_ssbos = buffers;
   if (b.shader->info.stage == MESA_SHADER_COMPUTE) {
      b.shader->info.workgroup_size[0] = width;
      b.shader->info.workgroup_size[1] = b.shader->info.workgroup_size[2] = 1;
   }
   nir_builder *builder = ralloc(b.shader, nir_builder);
   if (!builder) {
      ralloc_free(b.shader);
      return NULL;
   }
   *builder = b;
   return builder;
}

nir_variable *
pectin_fixed_input(nir_builder *b, const char *name, unsigned slot, unsigned width, unsigned location)
{
   if (slot > 3 || width < 2 || width > 4)
      abort();
   nir_variable *v = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec_type(width), name);
   v->data.driver_location = location;
   if (b->shader->info.stage == MESA_SHADER_FRAGMENT) {
      v->data.location = VARYING_SLOT_VAR0 + slot;
      v->data.interpolation = INTERP_MODE_SMOOTH;
   } else {
      v->data.location = VERT_ATTRIB_GENERIC0 + slot;
   }
   return v;
}

nir_variable *
pectin_fixed_output(nir_builder *b, const char *name, unsigned slot, unsigned location)
{
   static const unsigned outputs[] = {
      VARYING_SLOT_POS, VARYING_SLOT_VAR0, VARYING_SLOT_VAR1, VARYING_SLOT_VAR2, FRAG_RESULT_DATA0,
   };
   if (slot >= ARRAY_SIZE(outputs))
      abort();
   nir_variable *v = nir_variable_create(b->shader, nir_var_shader_out, glsl_vec4_type(), name);
   v->data.location = outputs[slot];
   v->data.driver_location = location;
   return v;
}

nir_def *pectin_fixed_load(nir_builder *b, nir_variable *v) { return nir_load_var(b, v); }
void pectin_fixed_store(nir_builder *b, nir_variable *v, nir_def *value)
{
   if (v->data.mode != nir_var_shader_out || value->num_components != 4)
      abort();
   nir_store_var(b, v, value, 15);
}

nir_def *
pectin_fixed_constant(nir_builder *b, unsigned offset, unsigned size)
{
   if (size != 1 && size != 4)
      abort();
   unsigned bytes = 4 * size;
   return nir_load_ubo(b, size, 32, nir_imm_int(b, 0), nir_imm_int(b, offset),
                       .align_mul = bytes, .range_base = offset, .range = bytes);
}

nir_def *pectin_fixed_buffer(nir_builder *b, unsigned index, nir_def *address)
{
   return nir_load_ssbo(b, 1, 32, nir_imm_int(b, index), address, .align_mul = 4);
}

void pectin_fixed_write(nir_builder *b, nir_def *value, nir_def *offset)
{
   nir_store_ssbo(b, value, nir_imm_int(b, 0), offset, .write_mask = 1, .align_mul = 4);
}

nir_def *pectin_fixed_gid(nir_builder *b) { return nir_load_global_invocation_id(b, 32); }
void pectin_fixed_push_if(nir_builder *b, nir_def *predicate) { nir_push_if(b, predicate); }
void pectin_fixed_pop_if(nir_builder *b) { nir_pop_if(b, NULL); }

nir_def *pectin_fixed_sample(nir_builder *b, nir_def *uv)
{
   if (uv->num_components < 2)
      abort();
   nir_def *coord = nir_vec2(b, nir_channel(b, uv, 0), nir_channel(b, uv, 1));
   nir_tex_instr *op = nir_tex_instr_create(b->shader, 1);
   op->op = nir_texop_tex;
   op->sampler_dim = GLSL_SAMPLER_DIM_2D;
   op->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
   op->coord_components = 2;
   op->dest_type = nir_type_float32;
   nir_def_init(&op->instr, &op->def, 4, 32);
   nir_builder_instr_insert(b, &op->instr);
   return &op->def;
}

nir_def *pectin_fixed_channel(nir_builder *b, nir_def *value, unsigned index)
{
   if (index >= value->num_components)
      abort();
   return nir_channel(b, value, index);
}

nir_def *pectin_fixed_vec3(nir_builder *b, nir_def *x, nir_def *y, nir_def *z)
{
   return nir_vec3(b, x, y, z);
}

nir_def *pectin_fixed_vec4(nir_builder *b, nir_def *x, nir_def *y, nir_def *z, nir_def *w)
{
   return nir_vec4(b, x, y, z, w);
}

nir_def *pectin_fixed_zero(nir_builder *b) { return nir_imm_vec4(b, 0, 0, 0, 0); }
nir_def *pectin_fixed_float(nir_builder *b, float value) { return nir_imm_float(b, value); }
nir_def *pectin_fixed_int(nir_builder *b, int value) { return nir_imm_int(b, value); }

#define UNARY(op) nir_def *pectin_fixed_##op(nir_builder *b, nir_def *x) { return nir_##op(b, x); }
#define BINARY(op, type) \
   nir_def *pectin_fixed_##op(nir_builder *b, nir_def *x, type y) { return nir_##op(b, x, y); }
#define TERNARY(op) \
   nir_def *pectin_fixed_##op(nir_builder *b, nir_def *x, nir_def *y, nir_def *z) \
   { return nir_##op(b, x, y, z); }

UNARY(f2i32)
UNARY(ffloor)
UNARY(frsq)
UNARY(fsat)
UNARY(u2f32)
UNARY(unpack_half_2x16)
BINARY(fadd, nir_def *)
BINARY(fdot3, nir_def *)
BINARY(feq, nir_def *)
BINARY(flt, nir_def *)
BINARY(fmax, nir_def *)
BINARY(fmin, nir_def *)
BINARY(fmul, nir_def *)
BINARY(fmul_imm, float)
BINARY(fpow, nir_def *)
BINARY(fsub, nir_def *)
BINARY(iadd, nir_def *)
BINARY(iadd_imm, int)
BINARY(iand_imm, unsigned)
BINARY(imax, nir_def *)
BINARY(imin, nir_def *)
BINARY(imul, nir_def *)
BINARY(ine_imm, unsigned)
BINARY(ishl_imm, unsigned)
BINARY(ult, nir_def *)
BINARY(ushr, nir_def *)
BINARY(ushr_imm, unsigned)
TERNARY(bcsel)
TERNARY(flrp)
