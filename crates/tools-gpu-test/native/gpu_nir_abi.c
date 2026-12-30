/* Mesa's generated NIR builders, shader slots and serialization API for
 * crates/tools-gpu-test/src/ffi/nir.rs. Each builder owns one shader. */
#include "mfv3d.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"

nir_shader *
pectin_gpu_deserialize(struct mf_device *dev, const uint8_t *bytes, size_t count)
{
   struct blob_reader reader;
   blob_reader_init(&reader, bytes, count);
   return nir_deserialize(NULL, mf_nir_options(dev), &reader);
}

_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8, "ffi/nir.rs Storage");

nir_shader *
pectin_gpu_shader(struct mf_device *dev, nir_builder *b, uint32_t stage, const char *name)
{
   static const mesa_shader_stage stages[] = { MESA_SHADER_VERTEX, MESA_SHADER_FRAGMENT, MESA_SHADER_COMPUTE };
   _Static_assert(ARRAY_SIZE(stages) == 3, "ffi/nir.rs Stage");
   *b = nir_builder_init_simple_shader(stages[stage], mf_nir_options(dev), "%s", name);
   return b->shader;
}

nir_variable *
pectin_gpu_variable(nir_builder *b, uint32_t slot, uint32_t width, const char *name)
{
   /* Slot order matches ffi/nir.rs. Mesa uses a separate location space
    * for vertex attributes, varyings and fragment results. */
   static const struct {
      nir_variable_mode mode;
      int location;
      bool smooth;
   } slots[] = {
      { nir_var_shader_in, VERT_ATTRIB_GENERIC0, false },
      { nir_var_shader_in, VERT_ATTRIB_GENERIC1, false },
      { nir_var_shader_out, VARYING_SLOT_POS, false },
      { nir_var_shader_out, VARYING_SLOT_VAR0, false },
      { nir_var_shader_in, VARYING_SLOT_VAR0, true },
      { nir_var_shader_out, FRAG_RESULT_DATA0, false },
   };
   _Static_assert(ARRAY_SIZE(slots) == 6, "ffi/nir.rs Slot");
   nir_variable *var = nir_variable_create(b->shader, slots[slot].mode, glsl_vec_type(width), name);
   var->data.location = slots[slot].location;
   if (slots[slot].smooth)
      var->data.interpolation = INTERP_MODE_SMOOTH;
   return var;
}

nir_def *pectin_gpu_read(nir_builder *b, nir_variable *var) { return nir_load_var(b, var); }

void
pectin_gpu_write(nir_builder *b, nir_variable *var, nir_def *value)
{
   nir_store_var(b, var, value, nir_component_mask(value->num_components));
}

void
pectin_gpu_workgroup(nir_builder *b, const uint32_t size[3])
{
   b->shader->info.workgroup_size[0] = size[0];
   b->shader->info.workgroup_size[1] = size[1];
   b->shader->info.workgroup_size[2] = size[2];
}

#if 0 /* Retained vertex and fragment builders. Rust emits both stages directly. */
/* Both vertex layouts pass attribute 1 through unchanged. */
nir_shader *
pectin_gpu_vertex(struct mf_device *dev, const char *name, const char *attr, const char *varying,
                  uint32_t position_width, uint32_t varying_width)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(dev), "%s", name);
   nir_variable *pos = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec_type(position_width), "pos");
   pos->data.location = VERT_ATTRIB_GENERIC0;
   nir_variable *in = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec_type(varying_width), attr);
   in->data.location = VERT_ATTRIB_GENERIC1;
   nir_variable *out_pos = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "position");
   out_pos->data.location = VARYING_SLOT_POS;
   nir_variable *out = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec_type(varying_width), varying);
   out->data.location = VARYING_SLOT_VAR0;
   nir_def *p = nir_load_var(&b, pos);
   nir_store_var(&b, out_pos,
                 nir_vec4(&b, nir_channel(&b, p, 0), nir_channel(&b, p, 1),
                          position_width == 3 ? nir_channel(&b, p, 2) : nir_imm_float(&b, 0.0f),
                          nir_imm_float(&b, 1.0f)), 0xf);
   nir_store_var(&b, out, nir_load_var(&b, in), nir_component_mask(varying_width));
   return b.shader;
}

nir_shader *
pectin_gpu_fragment(struct mf_device *dev, const char *name, const char *varying, uint32_t width,
                    nir_def *(*emit)(nir_builder *, nir_def *))
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(dev), "%s", name);
   if (!emit)
      return b.shader;
   nir_variable *in = NULL;
   if (width) {
      in = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec_type(width), varying);
      in->data.location = VARYING_SLOT_VAR0;
      in->data.interpolation = INTERP_MODE_SMOOTH;
   }
   nir_variable *out = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "color");
   out->data.location = FRAG_RESULT_DATA0;
   nir_store_var(&b, out, emit(&b, in ? nir_load_var(&b, in) : NULL), 0xf);
   return b.shader;
}
#endif

nir_def *
pectin_gpu_sample(nir_builder *b, nir_def *uv)
{
   nir_tex_instr *tex = nir_tex_instr_create(b->shader, 1);
   tex->sampler_dim = GLSL_SAMPLER_DIM_2D;
   tex->op = nir_texop_tex;
   tex->dest_type = nir_type_float32;
   tex->coord_components = 2;
   tex->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, uv);
   nir_def_init(&tex->instr, &tex->def, 4, 32);
   nir_builder_instr_insert(b, &tex->instr);
   return &tex->def;
}

nir_def *pectin_gpu_vec2(nir_builder *b, float x, float y) { return nir_imm_vec2(b, x, y); }
nir_def *pectin_gpu_float(nir_builder *b, float x) { return nir_imm_float(b, x); }
nir_def *pectin_gpu_channel(nir_builder *b, nir_def *v, uint32_t i)
{
   return i < v->num_components ? nir_channel(b, v, i) : NULL;
}
nir_def *pectin_gpu_rgba(nir_builder *b, nir_def *r, nir_def *g, nir_def *blue, nir_def *a)
{
   return nir_vec4(b, r, g, blue, a);
}
nir_def *pectin_gpu_color(nir_builder *b, float r, float g, float blue, float a)
{
   return nir_imm_vec4(b, r, g, blue, a);
}

#if 0 /* Retained compute builder. Rust sets the group size before emitting the kernel. */
nir_shader *
pectin_gpu_compute(struct mf_device *dev, const char *name, uint32_t width, void (*emit)(nir_builder *))
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(dev), "%s", name);
   b.shader->info.workgroup_size[0] = width;
   b.shader->info.workgroup_size[1] = 1;
   b.shader->info.workgroup_size[2] = 1;
   emit(&b);
   return b.shader;
}
#endif

nir_def *pectin_gpu_gid(nir_builder *b) { return nir_channel(b, nir_load_global_invocation_id(b, 32), 0); }
nir_def *pectin_gpu_lid(nir_builder *b) { return nir_channel(b, nir_load_local_invocation_id(b), 0); }
nir_def *pectin_gpu_byte_offset(nir_builder *b, nir_def *index) { return nir_ishl_imm(b, index, 2); }

nir_def *
pectin_gpu_load(nir_builder *b, uint32_t slot, nir_def *offset)
{
   return nir_load_ssbo(b, 1, 32, nir_imm_int(b, slot), offset, .align_mul = 4);
}

nir_def *
pectin_gpu_uniform(nir_builder *b, uint32_t slot)
{
   return nir_load_ubo(b, 1, 32, nir_imm_int(b, slot), nir_imm_int(b, 0), .align_mul = 4, .range = 16);
}

void
pectin_gpu_store(nir_builder *b, uint32_t slot, nir_def *offset, nir_def *value)
{
   nir_store_ssbo(b, value, nir_imm_int(b, slot), offset, .write_mask = 1, .align_mul = 4);
}

nir_variable *
pectin_gpu_shared(nir_builder *b, uint32_t size)
{
   return nir_variable_create(b->shader, nir_var_mem_shared, glsl_array_type(glsl_uint_type(), size, 4), "tile");
}

nir_deref_instr *pectin_gpu_base(nir_builder *b, nir_variable *var) { return nir_build_deref_var(b, var); }
nir_def *pectin_gpu_fmul(nir_builder *b, nir_def *x, nir_def *y) { return nir_fmul(b, x, y); }
nir_def *pectin_gpu_fadd(nir_builder *b, nir_def *x, nir_def *y) { return nir_fadd(b, x, y); }
nir_def *pectin_gpu_iadd(nir_builder *b, nir_def *x, nir_def *y) { return nir_iadd(b, x, y); }
nir_def *pectin_gpu_increment(nir_builder *b, nir_def *x) { return nir_iadd_imm(b, x, 1); }
nir_def *pectin_gpu_mask(nir_builder *b, nir_def *x, uint32_t mask) { return nir_iand_imm(b, x, mask); }
nir_def *pectin_gpu_subtract(nir_builder *b, uint32_t x, nir_def *y) { return nir_isub(b, nir_imm_int(b, x), y); }

void
pectin_gpu_store_shared(nir_builder *b, nir_deref_instr *base, nir_def *i, nir_def *v)
{
   nir_store_deref(b, nir_build_deref_array(b, base, i), v, 1);
}

nir_def *
pectin_gpu_load_shared(nir_builder *b, nir_deref_instr *base, nir_def *i)
{
   return nir_load_deref(b, nir_build_deref_array(b, base, i));
}

void
pectin_gpu_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}
