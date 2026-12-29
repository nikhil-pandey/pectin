/* Mesa graph operations from graphics/compiler/air2nir.c at 37a253b.
 * Rust owns the translator and its outputs. Only this file interprets the
 * stack builder, intrusive lists, shader arena and generation-specific fields. */
#include "air2nir.h"
#include "air_analysis.h"
#include "air_lower.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "compiler/glsl_types.h"
#include "compiler/nir/nir.h"
#include "util/u_dynarray.h"
#include "compiler/nir/nir_builder.h"
#include "util/half_float.h"
#include "util/hash_table.h"
#include "util/ralloc.h"

_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_FRAGMENT == 4 && MESA_SHADER_COMPUTE == 5,
               "AIR stages in llvm/ir/entry.rs");
_Static_assert(MF_AIR_INLINE_SAMPLER_BASE == 16 && MF_AIR_MAX_INLINE_SAMPLERS == 8,
               "AIR inline samplers");
_Static_assert(MF_AIR_MAX_VARYINGS == 32 && sizeof(struct mf_air_varyings) == 4100 &&
               _Alignof(struct mf_air_varyings) == 4 && offsetof(struct mf_air_varyings, names) == 4,
               "Rust AIR varying slots");
_Static_assert(sizeof(struct mf_air_info) == 704 && _Alignof(struct mf_air_info) == 8 &&
               offsetof(struct mf_air_info, stage) == 0 && offsetof(struct mf_air_info, vertex_input_mask) == 4 &&
               offsetof(struct mf_air_info, vertex_input_components) == 8 && offsetof(struct mf_air_info, buffer_mask) == 24 &&
               offsetof(struct mf_air_info, buffer_size) == 28 && offsetof(struct mf_air_info, texture_mask) == 152 &&
               offsetof(struct mf_air_info, sampler_mask) == 156 && offsetof(struct mf_air_info, render_target_mask) == 160 &&
               offsetof(struct mf_air_info, inline_sampler_count) == 164 && offsetof(struct mf_air_info, inline_sampler_bits) == 168 &&
               offsetof(struct mf_air_info, instructions) == 232 && offsetof(struct mf_air_info, blocks) == 236 &&
               offsetof(struct mf_air_info, phis) == 240 && offsetof(struct mf_air_info, function_constants) == 248 &&
               offsetof(struct mf_air_info, fb_fetch_mask) == 264 && offsetof(struct mf_air_info, texture_dim) == 268 &&
               offsetof(struct mf_air_info, imageblock_pixel_bytes) == 284 && offsetof(struct mf_air_info, imageblock_shared_base) == 288 &&
               offsetof(struct mf_air_info, imageblock_min_w) == 292 && offsetof(struct mf_air_info, imageblock_min_h) == 296 &&
               offsetof(struct mf_air_info, tile_rt_mask) == 300 && offsetof(struct mf_air_info, tg_buffer_mask) == 304 &&
               offsetof(struct mf_air_info, tg_buffer_size) == 308 && offsetof(struct mf_air_info, writes_layer) == 432 &&
               offsetof(struct mf_air_info, reads_layer) == 433 && offsetof(struct mf_air_info, writes_stencil) == 434 &&
               offsetof(struct mf_air_info, writes_point_size) == 435 && offsetof(struct mf_air_info, reads_point_coord) == 436 &&
               offsetof(struct mf_air_info, reads_addresses) == 437 && offsetof(struct mf_air_info, writes_addresses) == 438 &&
               offsetof(struct mf_air_info, arg_resources) == 440 && offsetof(struct mf_air_info, arg_resource_count) == 696,
               "AIR shader info");
_Static_assert(MF_AIR_TG_PARAM_OFF == 4384 && MF_AIR_IB_PARAM_UBO == 31 && MF_AIR_IB_PARAM_OFF == 272 &&
               MF_AIR_MAX_TG_BUFFERS == 31 && MF_AIR_CL_ARGUMENTS == 3,
               "AIR interface parameters");
/* Dimension IDs in crates/graphics-air/src/air2nir/texture.rs, also
 * recorded in mf_air_info.texture_dim for the driver. */
_Static_assert(MF_AIR_TEX_2D == 0 && MF_AIR_TEX_1D == 1 && MF_AIR_TEX_1D_ARRAY == 2 &&
               MF_AIR_TEX_CUBE == 3 && MF_AIR_TEX_2D_ARRAY == 4 && MF_AIR_TEX_3D == 5 &&
               MF_AIR_TEX_CUBE_ARRAY == 6 && MF_AIR_TEX_2D_DEPTH == 7 && MF_AIR_TEX_2D_ARRAY_DEPTH == 8 &&
               MF_AIR_TEX_CUBE_DEPTH == 9 && MF_AIR_TEX_2D_MS == 10 && MF_AIR_TEX_2D_MS_DEPTH == 11 &&
               MF_AIR_TEX_CUBE_ARRAY_DEPTH == 12, "AIR texture dimension IDs");
_Static_assert(MF_AIR_TILE_MAX_RTS == 8 && MF_AIR_TILE_RT_SLOT(0) == 15 && MF_AIR_TILE_RT_SLOT(7) == 8,
               "AIR tile texture slots");
_Static_assert(MF_AIR_CL_RANGE == 0 && MF_AIR_CL_IMAGES == 2 &&
               MF_AIR_IB_PARAM_UBO == 31 && MF_AIR_GRID_PARAM_OFF == 0, "AIR buffers in opencl.rs and compute.rs");
/* A texture or sampler in an argument buffer gets a slot of its own. */
_Static_assert(MF_AIR_MAX_ARG_RESOURCES == 32 &&
               sizeof(struct mf_air_arg_resource) == 8 && _Alignof(struct mf_air_arg_resource) == 4 &&
               offsetof(struct mf_air_arg_resource, offset) == 0 && offsetof(struct mf_air_arg_resource, buffer) == 4 &&
               offsetof(struct mf_air_arg_resource, slot) == 5 && offsetof(struct mf_air_arg_resource, sampler) == 6,
               "AIR argument resource layout");
_Static_assert(MF_AIR_MAX_FUNCTION_CONSTANTS == 128 && MF_AIR_FC_BYTES == 16 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, value) == 16, "Metal function constant values");
_Static_assert(sizeof(struct mf_air_linked_function) == 24 && _Alignof(struct mf_air_linked_function) == 8 &&
               offsetof(struct mf_air_linked_function, bitcode) == 8 &&
               offsetof(struct mf_air_linked_function, size) == 16, "linked functions in llvm/translate.rs");

struct phi_var {
   LLVMValueRef phi;
   void *var;
   nir_variable *which;  /* pointer phi over several buffers: the buffer's number */
   nir_variable *nn;  /* pointer phi that may be null: its 1-bit "not null" temporary */
};

_Static_assert(sizeof(struct phi_var) == 32 && _Alignof(struct phi_var) == 8 &&
               offsetof(struct phi_var, phi) == 0 && offsetof(struct phi_var, var) == 8 &&
               offsetof(struct phi_var, which) == 16 && offsetof(struct phi_var, nn) == 24,
               "AIR phi destinations");

struct ablock {
   nir_block *block;
   nir_instr *end_nop;
};

/* This record lives on the Rust entry's stack until its last shader operation.
 * The builder at offset zero lets the builder APIs borrow that same storage. */
struct graph {
   nir_builder b;
   struct hash_table *vals, *blocks;
   struct util_dynarray phis, aggphis;
};
_Static_assert(sizeof(struct graph) == 104 && _Alignof(struct graph) == 8 &&
               offsetof(struct graph, b) == 0, "opaque AIR graph storage");

nir_shader *
pectin_air_create_graph(struct graph *c, struct mf_device *dev, const char *name, int stage,
                        uint32_t workgroup_x)
{
   c->vals = _mesa_pointer_hash_table_create(NULL);
   c->b = nir_builder_init_simple_shader(stage, mf_nir_options(dev), "%s", name);
   if (workgroup_x) {
      c->b.shader->info.workgroup_size[0] = workgroup_x;
      c->b.shader->info.workgroup_size[1] = 1;
      c->b.shader->info.workgroup_size[2] = 1;
   }
   return c->b.shader;
}

void
pectin_air_sample_shading(nir_builder *b, bool enabled)
{
   b->shader->info.fs.uses_sample_shading = enabled;
}

void
pectin_air_validate(nir_shader *shader)
{
   nir_validate_shader(shader, "air2nir");
}

void
pectin_air_print(nir_shader *shader)
{
   nir_print_shader(shader, stderr);
}

void
pectin_air_free_graph(struct graph *c)
{
   _mesa_hash_table_destroy(c->vals, NULL);
}

/* Each cache entry has a stable address across insertions. Only the Rust
 * resolver interprets the payload. The table owns all entries until release. */
void *
pectin_air_cached(struct graph *c, LLVMValueRef v)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   return he ? he->data : NULL;
}

void *
pectin_air_insert(struct graph *c, LLVMValueRef v, size_t size)
{
   void *entry = rzalloc_size(c->vals, size);
   /* As in new_val, allocation failure is fatal. Rust receives a NonNull entry. */
   if (!entry)
      abort();
   _mesa_hash_table_insert(c->vals, v, entry);
   return entry;
}

void
pectin_air_shared_layout(nir_builder *b)
{
   b->shader->info.shared_memory_explicit_layout = true;
}

_Static_assert(sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8, "opaque cursor storage");
void
pectin_air_constant_cursor(nir_builder *b, nir_def *after, nir_cursor *saved)
{
   *saved = b->cursor;
   b->cursor = after ? nir_after_instr(nir_def_instr(after)) : nir_before_impl(b->impl);
}

void *
pectin_air_pointer_table(struct graph *c)
{
   return _mesa_pointer_hash_table_create(c ? c->vals : NULL);
}

void
pectin_air_free_pointer_table(void *data)
{
   _mesa_hash_table_destroy(data, NULL);
}

bool
pectin_air_pointer_seen(void *data, void *v, bool record)
{
   struct hash_table *seen = data;
   if (_mesa_hash_table_search(seen, v))
      return true;
   if (record)
      _mesa_hash_table_insert(seen, v, v);
   return false;
}

nir_variable *
pectin_air_phi_local(nir_builder *b, unsigned n, unsigned bits, bool f, bool aggregate)
{
   enum glsl_base_type bt;
   switch (bits) {
   case 1:  bt = GLSL_TYPE_BOOL; break;
   case 8:  bt = GLSL_TYPE_UINT8; break;
   case 16: bt = f ? GLSL_TYPE_FLOAT16 : GLSL_TYPE_UINT16; break;
   case 64: bt = GLSL_TYPE_UINT64; break;
   default: bt = f ? GLSL_TYPE_FLOAT : GLSL_TYPE_UINT; break;
   }
   const struct glsl_type *type = glsl_vector_type(bt, n);
   return type ? nir_local_variable_create(b->impl, type, aggregate ? "sphi" : "phi") : NULL;
}

/* Only Mesa's variable layout and generated input builders require its headers. */
nir_def *
pectin_air_input_variable(nir_builder *b, enum mf_air_input_op op, const struct mf_air_io_plan *plan,
                          const char *name)
{
   const unsigned loc = plan->location;
   switch (op) {
   case AIR_IN_UNDEF:
      return nir_undef(b, plan->components, plan->bits);
   case AIR_IN_VERTEX:
   case AIR_IN_FLAT:
   case AIR_IN_LINEAR:
   case AIR_IN_SMOOTH: {
      const struct glsl_type *gt = glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, gt, name);
      if (op == AIR_IN_VERTEX) {
         var->data.location = VERT_ATTRIB_GENERIC0 + loc;
      } else {
         var->data.location = VARYING_SLOT_VAR0 + loc;
         var->data.interpolation = op == AIR_IN_FLAT ? INTERP_MODE_FLAT :
                                   op == AIR_IN_LINEAR ? INTERP_MODE_NOPERSPECTIVE : INTERP_MODE_SMOOTH;
         var->data.centroid = plan->centroid;
         var->data.sample = plan->sample;
      }
      if (plan->center) {
         nir_deref_instr *dv = nir_build_deref_var(b, var);
         return nir_interp_deref_at_offset(b, plan->components, 32, &dv->def, nir_imm_vec2(b, 0.0f, 0.0f));
      }
      return nir_load_var(b, var);
   }
   case AIR_IN_SAMPLE_ID:
      return nir_load_sample_id(b);
   case AIR_IN_SAMPLE_MASK:
      return nir_load_sample_mask_in(b);
   case AIR_IN_POSITION: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec4_type(), "air.position");
      var->data.location = VARYING_SLOT_POS;
      var->data.interpolation = INTERP_MODE_NOPERSPECTIVE;
      return nir_load_var(b, var);
   }
   case AIR_IN_FETCH: {
      nir_def *comp[4];
      for (unsigned i = 0; i < 4; i++)
         comp[i] = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, (int)loc), .base = 0, .component = i);
      return nir_vec(b, comp, plan->components);
   }
   case AIR_IN_LAYER: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_uint_type(),
                                              "air.render_target_array_index");
      var->data.location = VARYING_SLOT_LAYER;
      var->data.interpolation = INTERP_MODE_FLAT;
      return nir_load_var(b, var);
   }
   case AIR_IN_FRONT_FACE:
      return nir_load_front_face(b, 1);
   case AIR_IN_POINT_COORD: {
      nir_variable *var = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec_type(2), "air.point_coord");
      var->data.location = VARYING_SLOT_PNTC;
      return nir_load_var(b, var);
   }
   case AIR_IN_VERTEX_ID:
      return nir_load_vertex_id(b);
   case AIR_IN_INSTANCE_ID:
      return nir_load_instance_id(b);
   case AIR_IN_BASE_INSTANCE:
      return nir_load_base_instance(b);
   case AIR_IN_BASE_VERTEX:
      return nir_load_base_vertex(b);
   default:
      UNREACHABLE("resource inputs are bound directly in Rust");
   }
}

nir_def *
pectin_air_base_constant(nir_builder *b)
{
   nir_load_const_instr *base = nir_load_const_instr_create(b->shader, 1, 32);
   base->value[0].u32 = 0;
   nir_builder_instr_insert(b, &base->instr);
   return &base->def;
}

void
pectin_air_set_base(nir_def *value, uint32_t base)
{
   nir_def_as_load_const(value)->value[0].u32 = base;
}

nir_variable *
pectin_air_create_output(nir_builder *b, enum mf_air_output_op op, const struct mf_air_io_plan *plan,
                         const char *name)
{
   nir_shader *shader = b->shader;
   const struct glsl_type *type = op == AIR_OUT_CLIP ? glsl_array_type(glsl_float_type(), plan->components, 0) :
      glsl_vector_type(plan->floating ? GLSL_TYPE_FLOAT : GLSL_TYPE_INT, plan->components);
   nir_variable *var = nir_variable_create(shader, nir_var_shader_out, type, name);
   switch (op) {
   case AIR_OUT_ABSENT:
      UNREACHABLE("absent output has no variable");
   case AIR_OUT_CLIP:
      var->data.location = VARYING_SLOT_CLIP_DIST0;
      var->data.compact = true;
      shader->info.clip_distance_array_size = plan->components;
      break;
   case AIR_OUT_POSITION:    var->data.location = VARYING_SLOT_POS; break;
   case AIR_OUT_POINT_SIZE:  var->data.location = VARYING_SLOT_PSIZ; break;
   case AIR_OUT_VARYING:     var->data.location = VARYING_SLOT_VAR0 + plan->location; break;
   case AIR_OUT_COLOR:
   case AIR_OUT_SECOND_SOURCE:
      var->data.location = FRAG_RESULT_DATA0 + plan->location;
      if (op == AIR_OUT_SECOND_SOURCE)
         var->data.index = 1;
      break;
   case AIR_OUT_DEPTH:
      var->data.location = FRAG_RESULT_DEPTH;
      shader->info.fs.depth_layout = FRAG_DEPTH_LAYOUT_ANY;
      break;
   case AIR_OUT_STENCIL:     var->data.location = FRAG_RESULT_STENCIL; break;
   case AIR_OUT_SAMPLE_MASK: var->data.location = FRAG_RESULT_SAMPLE_MASK; break;
   case AIR_OUT_LAYER:       var->data.location = VARYING_SLOT_LAYER; break;
   }
   return var;
}

void
pectin_air_store_clip(nir_builder *b, nir_variable *var, nir_def *value, unsigned count)
{
   nir_deref_instr *array = nir_build_deref_var(b, var);
   for (unsigned i = 0; i < count; ++i)
      nir_store_deref(b, nir_build_deref_array_imm(b, array, i), nir_channel(b, value, i), 1);
}

nir_variable *
pectin_air_private_array(nir_builder *b, uint32_t words)
{
   return nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4), "priv");
}

uint16_t
pectin_air_half_bits(float value)
{
   return _mesa_float_to_half(value);
}

/* Rust lends the initialized words only while Mesa emits the entry stores. */
nir_variable *
pectin_air_constant_table(nir_builder *b, const uint8_t *bytes, uint32_t words)
{
   nir_variable *var = nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), words, 4), "ctab");
   for (unsigned i = 0; i < words; i++) {
      uint32_t w;
      memcpy(&w, bytes + 4 * i, 4);
      nir_store_deref(b, nir_build_deref_array_imm(b, nir_build_deref_var(b, var), i), nir_imm_int(b, (int)w), 1);
   }
   return var;
}

void
pectin_air_preserve(nir_builder *b, bool nan, bool inf)
{
   b->fp_math_ctrl &= ~(nir_fp_preserve_nan | nir_fp_preserve_inf);
   b->fp_math_ctrl |= (nan ? nir_fp_preserve_nan : 0) | (inf ? nir_fp_preserve_inf : 0);
}

static struct ablock *
ablock(struct graph *c, LLVMBasicBlockRef bb)
{
   struct hash_entry *he = _mesa_hash_table_search(c->blocks, bb);
   return he ? he->data : NULL;
}

bool
pectin_air_same_block(void *data, LLVMBasicBlockRef bb, nir_def *value)
{
   const struct ablock *translated = ablock(data, bb);
   return translated && nir_def_instr(value)->block == translated->block;
}

LLVMBasicBlockRef *
pectin_air_block_storage(struct graph *c, unsigned count)
{
   return ralloc_array(c->vals, LLVMBasicBlockRef, count);
}

void
pectin_air_create_blocks(struct graph *c, LLVMBasicBlockRef const *order, unsigned norder, bool multi)
{
   nir_builder *b = &c->b;
   nir_function_impl *impl = b->impl;
   c->blocks = _mesa_pointer_hash_table_create(c->vals);
   util_dynarray_init(&c->phis, c->vals);
   util_dynarray_init(&c->aggphis, c->vals);

   if (multi)
      impl->structured = false;
   for (unsigned i = 0; i < norder; i++) {
      struct ablock *ab = rzalloc(c->vals, struct ablock);
      if (i == 0) {
         ab->block = nir_start_block(impl);
      } else {
         ab->block = nir_block_create(b->impl);
         exec_list_push_tail(&impl->body, &ab->block->cf_node.node);
         ab->block->cf_node.parent = &impl->cf_node;
      }
      _mesa_hash_table_insert(c->blocks, order[i], ab);
   }
}

void
pectin_air_lower_blocks(nir_builder *b)
{
   nir_lower_goto_ifs(b->shader);
   nir_lower_vars_to_ssa(b->shader);
}

void
pectin_air_begin_block(struct graph *c, LLVMBasicBlockRef bb)
{
   c->b.cursor = nir_after_block(ablock(c, bb)->block);
}

/* Rust borrows both the completed phi lists and the aggregate member arrays
 * as slices. Check allocations before copying into any nonempty range. */
void
pectin_air_append_phi(struct graph *c, struct phi_var phi, bool aggregate, unsigned count)
{
   if (aggregate) {
      nir_variable **vars = ralloc_array(c->vals, nir_variable *, count);
      if (count) {
         if (!vars)
            abort();
         memcpy(vars, phi.var, sizeof(*vars) * count);
      }
      phi.var = vars;
   }
   struct util_dynarray *list = aggregate ? &c->aggphis : &c->phis;
   void *slot = util_dynarray_grow(list, struct phi_var, 1);
   if (!slot)
      abort();
   memcpy(slot, &phi, sizeof(phi));
}

const struct phi_var *
pectin_air_phis(struct graph *c, bool aggregate, unsigned *count)
{
   struct util_dynarray *vars = aggregate ? &c->aggphis : &c->phis;
   *count = util_dynarray_num_elements(vars, struct phi_var);
   return vars->data;
}

void
pectin_air_end_block(struct graph *c, LLVMBasicBlockRef bb)
{
   ablock(c, bb)->end_nop = &nir_nop(&c->b)->instr;
}

void
pectin_air_jump(struct graph *c, LLVMBasicBlockRef yes, nir_def *cond, LLVMBasicBlockRef no)
{
   nir_builder *b = &c->b;
   nir_block *target = yes ? ablock(c, yes)->block : b->impl->end_block;
   if (no)
      nir_goto_if(b, target, cond, ablock(c, no)->block);
   else
      nir_goto(b, target);
}

bool
pectin_air_phi_cursor(struct graph *c, LLVMBasicBlockRef pred)
{
   struct ablock *block = ablock(c, pred);
   if (!block || !block->end_nop)
      return false;
   c->b.cursor = nir_after_instr(block->end_nop);
   return true;
}
