/* Mesa's inline builders, generated opcodes and packed shader fields for AIR. */
#include "air2nir.h"
#include "util/half_float.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "air_imageblock.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/hash_table.h"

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

/* Slot numbers and interpolation modes in air2nir/interface/bindings.rs. */
_Static_assert(VERT_ATTRIB_GENERIC0 == 15 && VARYING_SLOT_POS == 0 && VARYING_SLOT_PSIZ == 12 &&
               VARYING_SLOT_CLIP_DIST0 == 17 && VARYING_SLOT_LAYER == 22 && VARYING_SLOT_PNTC == 25 &&
               VARYING_SLOT_VAR0 == 32, "AIR vertex and varying slots");
_Static_assert(FRAG_RESULT_DEPTH == 0 && FRAG_RESULT_STENCIL == 1 && FRAG_RESULT_SAMPLE_MASK == 3 &&
               FRAG_RESULT_DATA0 == 4, "AIR fragment outputs");
_Static_assert(INTERP_MODE_NONE == 0 && INTERP_MODE_SMOOTH == 1 && INTERP_MODE_FLAT == 2 &&
               INTERP_MODE_NOPERSPECTIVE == 3, "AIR interpolation modes");

_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_in == 4 && nir_var_shader_out == 8 &&
               sizeof(enum glsl_base_type) == 4, "AIR shader variable types");
_Static_assert(sizeof(nir_load_const_instr) == 56 && _Alignof(nir_load_const_instr) == 8 &&
               offsetof(nir_load_const_instr, instr) == 0 && offsetof(nir_load_const_instr, def) == 32 &&
               offsetof(nir_load_const_instr, value) == 56 && sizeof(nir_const_value) == 8 &&
               offsetof(nir_const_value, u32) == 0 && sizeof(((nir_const_value *)0)->u32) == 4,
               "AIR imageblock constant");
_Static_assert(_Alignof(nir_deref_instr) == 8 && offsetof(nir_deref_instr, def) == 32,
               "AIR input dereference");

/* Mesa returns a builder by value. AIR owns its stack storage and cache. */
_Static_assert(sizeof(mesa_shader_stage) == 4 && sizeof(nir_builder) == 40 &&
               _Alignof(nir_builder) == 8 && offsetof(nir_builder, cursor) == 0 &&
               offsetof(nir_builder, fp_math_ctrl) == 20 && sizeof(((nir_builder *)0)->fp_math_ctrl) == 4 &&
               offsetof(nir_builder, shader) == 24 &&
               offsetof(nir_builder, impl) == 32, "AIR builder layout");
_Static_assert(sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8 &&
               offsetof(nir_intrinsic_instr, instr) == 0, "AIR cursor and end marker");
_Static_assert(sizeof(nir_function_impl) >= 160 && _Alignof(nir_function_impl) == 8 &&
               offsetof(nir_function_impl, end_block) == 80 &&
               offsetof(nir_function_impl, structured) == 152 && sizeof(((nir_function_impl *)0)->structured) == 1,
               "AIR implementation prefix");
_Static_assert(nir_fp_preserve_inf == 2 && nir_fp_preserve_nan == 4 &&
               nir_fp_preserve_sz_inf_nan == 7 && nir_fp_exact == 56, "AIR FP controls");
_Static_assert(_Alignof(nir_shader) == 8 && offsetof(nir_shader, info.workgroup_size) == 376 &&
               sizeof(((nir_shader *)0)->info.workgroup_size) == 6, "AIR workgroup dimensions");
_Static_assert(sizeof(struct hash_entry) == 24 && _Alignof(struct hash_entry) == 8 &&
               offsetof(struct hash_entry, data) == 16, "AIR pointer cache");

_Static_assert(NIR_MAX_VEC_COMPONENTS == 16, "update MAX_COMPONENTS in nir/math.rs");

/* src/nir/primitives.rs reads the two scalar fields and uses the generated
 * opcode IDs with Mesa's exported nir_build_alu1..4 functions. */
_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 &&
               offsetof(nir_def, num_components) == 20 && sizeof(((nir_def *)0)->num_components) == 1 &&
               offsetof(nir_def, bit_size) == 21 && sizeof(((nir_def *)0)->bit_size) == 1, "NIR definition");
_Static_assert(sizeof(nir_op) == 4, "NIR opcode");
#define ALU(name) const uint32_t pectin_air_op_##name = nir_op_##name
ALU(b2f32);
ALU(u2f32);
ALU(i2f32);
ALU(inot);
ALU(iand);
ALU(ior);
ALU(ishl);
ALU(ushr);
ALU(uge);
ALU(ilt);
ALU(fmul);
ALU(fmax);
ALU(flrp);
ALU(bcsel);
ALU(vec4);
#undef ALU

#define BUILDER(name) __typeof__(&nir_##name) const pectin_air_inline_##name = nir_##name
BUILDER(validate_shader);
BUILDER(build_deref_var);
BUILDER(build_deref_array_imm);
BUILDER(store_deref);
BUILDER(imm_vec2);
BUILDER(interp_deref_at_offset);
BUILDER(load_sample_id);
BUILDER(load_sample_mask_in);
BUILDER(load_front_face);
BUILDER(load_vertex_id);
BUILDER(load_instance_id);
BUILDER(load_base_instance);
BUILDER(load_base_vertex);
BUILDER(before_impl);
BUILDER(after_instr);
BUILDER(start_block);
BUILDER(nop);
BUILDER(def_block);
BUILDER(imm_false);
BUILDER(imm_vec3);
BUILDER(fmul_imm);
BUILDER(iadd_imm);
BUILDER(imul_imm);
BUILDER(isub_imm);
BUILDER(iand_imm);
BUILDER(ieq_imm);
BUILDER(uge_imm);
BUILDER(ult_imm);
BUILDER(ishl_imm);
BUILDER(ushr_imm);
BUILDER(channel);
BUILDER(ubitfield_extract_imm);
BUILDER(ibitfield_extract_imm);
#undef BUILDER

__typeof__(&glsl_vector_type) const pectin_air_vector_type = glsl_vector_type;
__typeof__(&_mesa_float_to_half) const pectin_air_inline_half = _mesa_float_to_half;

/* The generated load carries designated indices. The remaining setters
 * operate on bitfields in Mesa's shader and variable records. */
nir_def *
pectin_air_fetch_channel(nir_builder *b, nir_def *location, uint32_t component)
{
   return nir_load_tlb_color_brcm(b, 1, 32, location, .base = 0, .component = component);
}

void
pectin_air_sample_shading(nir_builder *b, bool enabled)
{
   b->shader->info.fs.uses_sample_shading = enabled;
}

void
pectin_air_shared_layout(nir_builder *b)
{
   b->shader->info.shared_memory_explicit_layout = true;
}

void
pectin_air_input_fields(nir_variable *var, uint32_t location, uint32_t interpolation,
                        bool centroid, bool sample)
{
   var->data.location = location;
   if (interpolation != INTERP_MODE_NONE)
      var->data.interpolation = interpolation;
   var->data.centroid = centroid;
   var->data.sample = sample;
}

void
pectin_air_output_fields(nir_builder *b, nir_variable *var, uint32_t location,
                         bool second_source, uint32_t clip_width, bool depth)
{
   var->data.location = location;
   var->data.index = second_source;
   if (clip_width) {
      var->data.compact = true;
      b->shader->info.clip_distance_array_size = clip_width;
   }
   if (depth)
      b->shader->info.fs.depth_layout = FRAG_DEPTH_LAYOUT_ANY;
}

/* Expose a resolved scalar's constant or iadd sources to nir/offset.rs.
 * Mesa owns move chasing, ALU opcodes and component swizzles. */
_Static_assert(sizeof(nir_scalar) == 16 && _Alignof(nir_scalar) == 8 &&
               offsetof(nir_scalar, def) == 0 && offsetof(nir_scalar, comp) == 8, "Mesa scalar layout");
uint32_t
pectin_nir_offset_term(nir_scalar s, uint32_t *constant, nir_scalar *left, nir_scalar *right)
{
   s = nir_scalar_chase_movs(s);
   if (nir_scalar_is_const(s)) {
      *constant = nir_scalar_as_uint(s);
      return 1;
   }
   if (!nir_scalar_is_alu(s) || nir_scalar_alu_op(s) != nir_op_iadd)
      return 0;
   *left = nir_scalar_chase_alu_src(s, 0);
   *right = nir_scalar_chase_alu_src(s, 1);
   return 2;
}

typedef nir_def *value;
#define OP(name) value pectin_nir_math_##name
#define UNARY(name) OP(name)(nir_builder *b, value x) { return nir_##name(b, x); }
#define BINARY(name) OP(name)(nir_builder *b, value x, value y) { return nir_##name(b, x, y); }
#define IMM(name, T) OP(name)(nir_builder *b, value x, T y) { return nir_##name(b, x, y); }

UNARY(atan)
UNARY(b2i32)
UNARY(ball)
UNARY(bany)
UNARY(bit_count)
UNARY(bitfield_reverse)
UNARY(ddx)
UNARY(ddy)
UNARY(f2f16)
UNARY(f2f32)
UNARY(f2i32)
UNARY(f2i64)
UNARY(f2u32)
UNARY(f2u64)
UNARY(fabs)
UNARY(fceil)
UNARY(fcos)
UNARY(fexp2)
UNARY(ffloor)
UNARY(ffract)
UNARY(find_lsb)
UNARY(flog2)
UNARY(fneg)
UNARY(frcp)
UNARY(fround_even)
UNARY(frsq)
UNARY(fsat)
UNARY(fsign)
UNARY(fsin)
UNARY(fsqrt)
UNARY(ftrunc)
UNARY(i2i32)
UNARY(iabs)
UNARY(ineg)
UNARY(pack_snorm_2x16)
UNARY(pack_snorm_4x8)
UNARY(pack_unorm_2x16)
UNARY(pack_unorm_4x8)
UNARY(u2u32)
UNARY(u2u64)
UNARY(uclz)
UNARY(ufind_msb)
UNARY(unpack_64_2x32_split_x)
UNARY(unpack_64_2x32_split_y)
UNARY(unpack_snorm_2x16)
UNARY(unpack_snorm_4x8)
UNARY(unpack_unorm_2x16)
UNARY(unpack_unorm_4x8)
BINARY(atan2)
BINARY(fadd)
BINARY(fdiv)
BINARY(fdot)
BINARY(feq)
BINARY(fge)
BINARY(flt)
BINARY(fmin)
BINARY(fneu)
BINARY(fpow)
BINARY(frem)
BINARY(fsub)
BINARY(iadd)
BINARY(idiv)
BINARY(ieq)
BINARY(ige)
BINARY(imax)
BINARY(imin)
BINARY(imul)
BINARY(imul_high)
BINARY(ine)
BINARY(irem)
BINARY(ishr)
BINARY(isub)
BINARY(ixor)
BINARY(ldexp)
BINARY(sge)
BINARY(udiv)
BINARY(ult)
BINARY(umax)
BINARY(umin)
BINARY(umod)
BINARY(umul_high)
BINARY(vector_extract)
IMM(bitcast_vector, uint32_t)
IMM(fadd_imm, double)
IMM(ilt_imm, uint64_t)
IMM(ine_imm, uint64_t)
IMM(ior_imm, uint64_t)
IMM(ishr_imm, uint32_t)
OP(fsub_imm)(nir_builder *b, double x, value y) { return nir_fsub_imm(b, x, y); }
OP(imm_int)(nir_builder *b, int32_t x) { return nir_imm_int(b, x); }
OP(imm_true)(nir_builder *b) { return nir_imm_true(b); }
OP(imm_int_n)(nir_builder *b, uint64_t x, uint32_t bits) { return nir_imm_intN_t(b, x, bits); }
OP(imm_float_n)(nir_builder *b, double x, uint32_t bits) { return nir_imm_floatN_t(b, x, bits); }
OP(imm_zero)(nir_builder *b, uint32_t n, uint32_t bits) { return nir_imm_zero(b, n, bits); }
OP(input_undef)(nir_builder *b, uint32_t n, uint32_t bits) { return nir_undef(b, n, bits); }
OP(vector_insert)(nir_builder *b, value v, value x, value index) { return nir_vector_insert(b, v, x, index); }
OP(vector_insert_imm)(nir_builder *b, value v, value x, uint32_t i) { return nir_vector_insert_imm(b, v, x, i); }
OP(b2f)(nir_builder *b, value x, uint32_t bits) { return nir_b2fN(b, x, bits); }
OP(b2i)(nir_builder *b, value x, uint32_t bits) { return nir_b2iN(b, x, bits); }
OP(f2f)(nir_builder *b, value x, uint32_t bits) { return nir_f2fN(b, x, bits); }
OP(f2i)(nir_builder *b, value x, uint32_t bits) { return nir_f2iN(b, x, bits); }
OP(f2u)(nir_builder *b, value x, uint32_t bits) { return nir_f2uN(b, x, bits); }
OP(i2f)(nir_builder *b, value x, uint32_t bits) { return nir_i2fN(b, x, bits); }
OP(i2i)(nir_builder *b, value x, uint32_t bits) { return nir_i2iN(b, x, bits); }
OP(u2f)(nir_builder *b, value x, uint32_t bits) { return nir_u2fN(b, x, bits); }
OP(u2u)(nir_builder *b, value x, uint32_t bits) { return nir_u2uN(b, x, bits); }
OP(ubitfield_extract)(nir_builder *b, value x, value offset, value bits)
{
   return nir_ubitfield_extract(b, x, offset, bits);
}

/* Rust distinguishes predicates and numeric definitions. */
OP(pred_channel)(nir_builder *b, value x, uint32_t i) { return nir_channel(b, x, i); }
OP(equal_pred)(nir_builder *b, value x, value y) { return nir_ieq(b, x, y); }
OP(select_pred)(nir_builder *b, value p, value x, value y) { return nir_bcsel(b, p, x, y); }
OP(bit_and)(nir_builder *b, value x, value y) { return nir_iand(b, x, y); }
OP(bit_not)(nir_builder *b, value x) { return nir_inot(b, x); }
OP(or)(nir_builder *b, value x, value y) { return nir_ior(b, x, y); }
OP(xor)(nir_builder *b, value x, value y) { return nir_ixor(b, x, y); }

/* The format helpers use the vector width to read the channel sizes.
 * The Rust caller checks this before passing the vector. */
static const unsigned rgb565[] = {5, 6, 5};
OP(rgb565_unorm)(nir_builder *b, value x) { return nir_format_float_to_unorm(b, x, rgb565); }
OP(rgb565_pack)(nir_builder *b, value x) { return nir_format_pack_uint(b, x, rgb565, 3); }
static const unsigned rgb10a2[] = {10, 10, 10, 2};
OP(rgb10a2_unorm)(nir_builder *b, value x) { return nir_format_float_to_unorm(b, x, rgb10a2); }
OP(rgb10a2_float)(nir_builder *b, value x) { return nir_format_unorm_to_float(b, x, rgb10a2); }
OP(rgb10a2_pack)(nir_builder *b, value x) { return nir_format_pack_uint(b, x, rgb10a2, 4); }
OP(rgb10a2_unpack)(nir_builder *b, value x) { return nir_format_unpack_uint(b, x, rgb10a2, 4); }
OP(rgb)(nir_builder *b, value x) { return nir_trim_vector(b, x, 3); }
UNARY(format_linear_to_srgb)
UNARY(format_srgb_to_linear)

OP(vector)(nir_builder *b, value *values, uint32_t n) { return nir_vec(b, values, n); }

/* LocalType in nir/math.rs is shared by arithmetic, phi and interface variables. */
_Static_assert(GLSL_TYPE_UINT == 0 && GLSL_TYPE_INT == 1 && GLSL_TYPE_FLOAT == 2 && GLSL_TYPE_FLOAT16 == 3 &&
               GLSL_TYPE_UINT8 == 8 && GLSL_TYPE_UINT16 == 10 && GLSL_TYPE_UINT64 == 12 && GLSL_TYPE_BOOL == 14,
               "GLSL scalar types");

nir_variable *
pectin_nir_local(nir_builder *b, uint32_t kind, uint32_t width, const char *name)
{
   return nir_local_variable_create(nir_shader_get_entrypoint(b->shader),
                                    glsl_vector_type((enum glsl_base_type)kind, width), name);
}

OP(load)(nir_builder *b, nir_variable *var) { return nir_load_var(b, var); }
void pectin_nir_store(nir_builder *b, nir_variable *var, value x)
{
   nir_store_var(b, var, x, nir_component_mask(x->num_components));
}

bool pectin_nir_structured(nir_builder *b) { return b->impl->structured; }

nir_block *
pectin_nir_append_block(nir_builder *b)
{
   nir_block *block = nir_block_create(b->impl);
   exec_list_push_tail(&b->impl->body, &block->cf_node.node);
   block->cf_node.parent = &b->impl->cf_node;
   return block;
}

void pectin_nir_goto(nir_builder *b, nir_block *target) { nir_goto(b, target); }
void pectin_nir_goto_if(nir_builder *b, nir_block *target, value cond, nir_block *other)
{
   nir_goto_if(b, target, cond, other);
}
void pectin_nir_after_block(nir_builder *b, nir_block *block) { b->cursor = nir_after_block(block); }
void pectin_nir_break_if(nir_builder *b, value done) { nir_break_if(b, done); }

/* Mirror the texture enums and operand records in nir/texture.rs. Mesa
 * owns the variable-sized instruction, its sources and the shader flags. */
_Static_assert(GLSL_SAMPLER_DIM_1D == 0 && GLSL_SAMPLER_DIM_2D == 1 && GLSL_SAMPLER_DIM_3D == 2 &&
               GLSL_SAMPLER_DIM_CUBE == 3 && GLSL_SAMPLER_DIM_MS == 8, "sampler dimensions");
_Static_assert(nir_type_float32 == 160 && nir_type_int32 == 34 && nir_type_uint32 == 36, "texel types");
_Static_assert(nir_texop_tex == 0 && nir_texop_txb == 1 && nir_texop_txl == 2 && nir_texop_txd == 3 &&
               nir_texop_txf == 4 && nir_texop_txf_ms == 5 && nir_texop_txs == 8 && nir_texop_lod == 9 &&
               nir_texop_tg4 == 10 && nir_texop_query_levels == 11, "texture operations");
_Static_assert(nir_tex_src_coord == 0 && nir_tex_src_comparator == 2 && nir_tex_src_offset == 3 &&
               nir_tex_src_bias == 4 && nir_tex_src_lod == 5 && nir_tex_src_min_lod == 6 &&
               nir_tex_src_ms_index == 9 && nir_tex_src_ddx == 11 && nir_tex_src_ddy == 12, "texture sources");

struct pectin_tex_instr {
   uint32_t dim, op, type, texture, sampler;
   bool array, shadow;
   uint8_t coords, component;
};
struct pectin_tex_src {
   uint32_t kind;
   nir_def *def;
};
_Static_assert(_Alignof(struct pectin_tex_instr) == 4 && _Alignof(struct pectin_tex_src) == 8,
               "AIR texture record alignment");
_Static_assert(sizeof(struct pectin_tex_instr) == 24 && offsetof(struct pectin_tex_instr, array) == 20 &&
               offsetof(struct pectin_tex_instr, component) == 23 && sizeof(struct pectin_tex_src) == 16 &&
               offsetof(struct pectin_tex_src, def) == 8, "NIR texture records");

nir_def *
pectin_nir_texture(nir_builder *b, const struct pectin_tex_instr *spec,
                   const struct pectin_tex_src *sources, unsigned count, unsigned width)
{
   nir_tex_instr *t = nir_tex_instr_create(b->shader, count);
   t->sampler_dim = spec->dim;
   t->op = spec->op;
   t->dest_type = spec->type;
   t->texture_index = spec->texture;
   t->sampler_index = spec->sampler;
   t->is_array = spec->array;
   t->is_shadow = spec->shadow;
   t->coord_components = spec->coords;
   t->component = spec->component;
   for (unsigned i = 0; i < count; ++i)
      t->src[i] = nir_tex_src_for_ssa(sources[i].kind, sources[i].def);
   nir_def_init(&t->instr, &t->def, width, 32);
   nir_builder_instr_insert(b, &t->instr);
   return &t->def;
}

void
pectin_nir_image_store(nir_builder *b, uint32_t dim, bool array, uint32_t type, uint32_t slot,
                        nir_def *coord, nir_def *data, nir_def *lod)
{
   nir_image_store(b, nir_imm_int(b, slot), coord, nir_imm_int(b, 0), data, lod,
                   .image_dim = dim, .image_array = array, .src_type = type,
                   .format = type == nir_type_float32 ? PIPE_FORMAT_R32G32B32A32_FLOAT
                             : type == nir_type_int32 ? PIPE_FORMAT_R32G32B32A32_SINT
                                                       : PIPE_FORMAT_R32G32B32A32_UINT);
   if (slot + 1 > b->shader->info.num_images)
      b->shader->info.num_images = slot + 1;
   b->shader->info.writes_memory = true;
}

OP(pad_vec4)(nir_builder *b, value x) { return nir_pad_vec4(b, x); }
OP(raster_samples)(nir_builder *b) { return nir_load_rasterization_samples_amd(b); }

/* Generated Mesa builders for nir/simd.rs. Keep the table in Reduction order. */
static const nir_op reduction_ops[] = {
   nir_op_fadd, nir_op_iadd, nir_op_fmul, nir_op_imul, nir_op_fmin, nir_op_imin, nir_op_umin,
   nir_op_fmax, nir_op_imax, nir_op_umax, nir_op_iand, nir_op_ior, nir_op_ixor,
};
OP(reduce)(nir_builder *b, value x, uint32_t op, uint32_t cluster)
{
   return nir_reduce(b, x, .reduction_op = reduction_ops[op], .cluster_size = cluster);
}
OP(inclusive_scan)(nir_builder *b, value x, uint32_t op)
{
   return nir_inclusive_scan(b, x, .reduction_op = reduction_ops[op]);
}
OP(exclusive_scan)(nir_builder *b, value x, uint32_t op)
{
   return nir_exclusive_scan(b, x, .reduction_op = reduction_ops[op]);
}
OP(combine)(nir_builder *b, uint32_t op, value left, value right)
{
   return nir_build_alu2(b, reduction_ops[op], left, right);
}
OP(subgroup_id)(nir_builder *b) { return nir_load_subgroup_id(b); }
OP(num_subgroups)(nir_builder *b) { return nir_load_num_subgroups(b); }
OP(subgroup_size)(nir_builder *b) { return nir_load_subgroup_size(b); }
OP(subgroup_lane)(nir_builder *b) { return nir_load_subgroup_invocation(b); }
OP(local_index)(nir_builder *b) { return nir_load_local_invocation_index(b); }
OP(elect)(nir_builder *b) { return nir_elect(b, 1); }
OP(vote_any)(nir_builder *b, value x) { return nir_vote_any(b, 1, x); }
OP(vote_all)(nir_builder *b, value x) { return nir_vote_all(b, 1, x); }
OP(ballot)(nir_builder *b, value x) { return nir_ballot(b, 1, 32, x); }
UNARY(read_first_invocation)
BINARY(shuffle)
BINARY(shuffle_xor)
BINARY(shuffle_down)
BINARY(shuffle_up)
IMM(replicate, uint32_t)

void pectin_nir_demote(nir_builder *b) { nir_demote(b); }
void pectin_nir_writes_memory(nir_builder *b) { b->shader->info.writes_memory = true; }
void pectin_nir_workgroup_fence(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_NONE, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL,
               .memory_modes = nir_var_mem_shared | nir_var_mem_ssbo);
}

void pectin_nir_barrier(nir_builder *b, bool workgroup, bool ssbo)
{
   nir_barrier(b, .execution_scope = workgroup ? SCOPE_WORKGROUP : SCOPE_NONE,
               .memory_scope = workgroup ? SCOPE_WORKGROUP : SCOPE_SUBGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL,
               .memory_modes = nir_var_mem_shared | (ssbo ? nir_var_mem_ssbo : 0));
}
uint32_t pectin_nir_shared_size(nir_builder *b) { return b->shader->info.shared_size; }
void pectin_nir_set_shared_size(nir_builder *b, uint32_t size) { b->shader->info.shared_size = size; }
bool pectin_nir_in_entry(nir_builder *b, value x) { return nir_def_instr(x)->block == nir_start_block(b->impl); }

_Static_assert(sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8, "opaque cursor storage");
void pectin_nir_after_def(nir_builder *b, value x, nir_cursor *saved)
{
   *saved = b->cursor;
   b->cursor = nir_after_instr_and_phis(nir_def_instr(x));
}
void pectin_nir_restore_cursor(nir_builder *b, const nir_cursor *saved) { b->cursor = *saved; }

/* OpenCL queries in nir/opencl.rs. */
OP(global_invocation_id)(nir_builder *b) { return nir_load_global_invocation_id(b, 32); }
OP(local_invocation_id)(nir_builder *b) { return nir_load_local_invocation_id(b); }
OP(num_workgroups)(nir_builder *b) { return nir_load_num_workgroups(b); }
/* Keep Mesa's own dimension handling, including the clamp before extraction. */
OP(opencl_component)(nir_builder *b, value v, value d, bool size)
{
   return nir_bcsel(b, nir_ult_imm(b, d, 3), nir_vector_extract(b, v, nir_umin(b, d, nir_imm_int(b, 2))),
                    nir_imm_int(b, size));
}
OP(load_ubo32)(nir_builder *b, uint32_t width, value slot, value offset, uint32_t alignment)
{
   return nir_load_ubo(b, width, 32, slot, offset, .align_mul = alignment, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

/* Imageblock intrinsics in nir/imageblock.rs. */
OP(workgroup_id)(nir_builder *b) { return nir_load_workgroup_id(b); }
OP(workgroup_size)(nir_builder *b) { return nir_load_workgroup_size(b); }
IMM(trim_vector, uint32_t)

void
pectin_nir_tile_store(nir_builder *b, uint32_t slot, value coord, value pixel)
{
   nir_image_store(b, nir_imm_int(b, slot), nir_pad_vec4(b, coord), nir_imm_int(b, 0), nir_pad_vec4(b, pixel),
                   nir_imm_int(b, 0), .image_dim = GLSL_SAMPLER_DIM_2D, .image_array = false,
                   .format = PIPE_FORMAT_R32G32B32A32_FLOAT, .src_type = nir_type_float32);
   if (slot + 1 > b->shader->info.num_images)
      b->shader->info.num_images = slot + 1;
   b->shader->info.writes_memory = true;
}

void
pectin_nir_slice_store(nir_builder *b, uint32_t slot, value dst_size, value member, value origin, value lod,
                       bool is_float, uint32_t bits, uint32_t count)
{
   nir_image_store(b, nir_imm_int(b, slot), dst_size, member, origin, lod,
                   .image_dim = GLSL_SAMPLER_DIM_SUBPASS, .format = ib_slice_formats[is_float][bits == 32][count - 1],
                   .src_type = nir_type_uint32);
   if (slot + 1 > b->shader->info.num_images)
      b->shader->info.num_images = slot + 1;
   b->shader->info.writes_memory = true;
}

/* Structured NIR lists begin and end with a block. Keep Mesa's intrusive
 * list layout and temporary compiler options on this side of the ABI. */
nir_cf_node *
pectin_air_entry(nir_shader *s)
{
   return &nir_start_block(nir_shader_get_entrypoint(s))->cf_node;
}

nir_cf_node *
pectin_air_next(nir_cf_node *node)
{
   return nir_cf_node_next(node);
}

uint8_t
pectin_air_children(nir_cf_node *node, nir_cf_node **first, nir_cf_node **second)
{
   switch (node->type) {
   case nir_cf_node_if:
      *first = &nir_if_first_then_block(nir_cf_node_as_if(node))->cf_node;
      *second = &nir_if_first_else_block(nir_cf_node_as_if(node))->cf_node;
      return 1;
   case nir_cf_node_loop:
      *first = &nir_loop_first_block(nir_cf_node_as_loop(node))->cf_node;
      return 2;
   case nir_cf_node_block:
      nir_foreach_instr(instr, nir_cf_node_as_block(node)) {
         if (instr->type != nir_instr_type_deref)
            continue;
         nir_deref_instr *d = nir_instr_as_deref(instr);
         if (d->deref_type == nir_deref_type_array && nir_deref_mode_is(d, nir_var_function_temp) &&
             !nir_src_is_const(d->arr.index))
            return 3;
      }
      break;
   default:
      break;
   }
   return 0;
}

void
pectin_air_loop_control(nir_cf_node *node, bool allow)
{
   nir_cf_node_as_loop(node)->control = allow ? nir_loop_control_none : nir_loop_control_dont_unroll;
}

/* Pass numbers match Pass in nir/passes.rs. */
bool
pectin_air_optimize(nir_shader *s, uint8_t pass)
{
   bool progress = false;
   switch (pass) {
   case 0: NIR_PASS(progress, s, nir_lower_vars_to_ssa); break;
   case 1: NIR_PASS(progress, s, nir_lower_alu_to_scalar, NULL, NULL); break;
   case 2: NIR_PASS(progress, s, nir_opt_copy_prop); break;
   case 3: NIR_PASS(progress, s, nir_opt_constant_folding); break;
   case 4: NIR_PASS(progress, s, nir_opt_algebraic); break;
   case 5: NIR_PASS(progress, s, nir_opt_cse); break;
   case 6: NIR_PASS(progress, s, nir_opt_dce); break;
   case 7: NIR_PASS(progress, s, nir_opt_loop_unroll); break;
   case 8: NIR_PASS(progress, s, nir_lower_all_phis_to_scalar); break;
   case 9: NIR_PASS(progress, s, nir_lower_64bit_phis); break;
   case 10: NIR_PASS(progress, s, nir_lower_int64); break;
   case 11: NIR_PASS(progress, s, nir_lower_indirect_derefs_to_if_else_trees, nir_var_function_temp, UINT32_MAX); break;
   case 12: {
      const nir_lower_subgroups_options opts = {
         .subgroup_size = 16,
         .ballot_components = 1,
         .ballot_bit_size = 32,
         .lower_to_scalar = true,
         .lower_reduce = true,
         .lower_relative_shuffle = true,
         .lower_quad = true,
      };
      NIR_PASS(progress, s, nir_lower_subgroups, &opts);
      break;
   }
   case 13: NIR_PASS(progress, s, nir_lower_tex, &(nir_lower_tex_options){ .lower_txd = true }); break;
   default: abort();
   }
   return progress;
}

/* The cleanup and loop passes only inspect option values. Restore the
 * shader's borrowed options before this stack copy goes out of scope. */
bool
pectin_air_optimize_for_unroll(nir_shader *s, uint8_t pass, uint32_t limit)
{
   const nir_shader_compiler_options *own = s->options;
   nir_shader_compiler_options more = *own;
   more.max_unroll_iterations = limit;
   s->options = &more;
   const bool progress = pectin_air_optimize(s, pass);
   s->options = own;
   return progress;
}

void
pectin_air_zero_undef64(nir_shader *s)
{
   nir_foreach_function_impl(impl, s)
      nir_foreach_block(block, impl)
         nir_foreach_instr_safe(instr, block) {
            if (instr->type != nir_instr_type_undef || nir_instr_as_undef(instr)->def.bit_size != 64)
               continue;
            nir_def *u = &nir_instr_as_undef(instr)->def;
            nir_builder b = nir_builder_at(nir_before_instr(instr));
            nir_def_replace(u, nir_imm_zero(&b, u->num_components, 64));
         }
}

static bool
def_is_64(nir_def *d, void *found)
{
   if (d->bit_size == 64)
      *(bool *)found = true;
   return true;
}

bool
pectin_air_has_64bit_defs(nir_shader *s)
{
   bool left = false;
   nir_foreach_function_impl(impl, s)
      nir_foreach_block(block, impl)
         nir_foreach_instr(instr, block)
            nir_foreach_def(instr, def_is_64, &left);
   return left;
}

/* Mesa inline builders for nir/memory.rs. The private array dereference
 * stays live for both halves of a narrow read-modify-write. */
BINARY(pack_64_2x32_split)
IMM(channels, uint32_t)
bool pectin_nir_compute(nir_builder *b) { return b->shader->info.stage == MESA_SHADER_COMPUTE; }
nir_deref_instr *
pectin_nir_math_private_word(nir_builder *b, nir_variable *array, value offset)
{
   return nir_build_deref_array(b, nir_build_deref_var(b, array), nir_ushr_imm(b, offset, 2));
}
OP(load_word)(nir_builder *b, nir_deref_instr *word) { return nir_load_deref(b, word); }
void pectin_nir_store_word(nir_builder *b, nir_deref_instr *word, value v) { nir_store_deref(b, word, v, 1); }

OP(load_ubo)(nir_builder *b, value index, value off, uint32_t n, uint32_t bits, uint32_t align)
{
   return nir_load_ubo(b, n, bits, index, off, .align_mul = align, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}
OP(load_ssbo)(nir_builder *b, value index, value off, uint32_t n, uint32_t bits, uint32_t align)
{
   return nir_load_ssbo(b, n, bits, index, off, .align_mul = align, .align_offset = 0);
}
OP(load_shared)(nir_builder *b, value off, uint32_t n, uint32_t bits, uint32_t align)
{
   return nir_load_shared(b, n, bits, off, .align_mul = align, .align_offset = 0);
}
OP(load_global)(nir_builder *b, value addr, uint32_t n, uint32_t bits, uint32_t align)
{
   return nir_load_global_2x32(b, n, bits, addr, .align_mul = align, .align_offset = 0);
}

void pectin_nir_store_ssbo(nir_builder *b, value v, value index, value off, uint32_t align)
{
   nir_store_ssbo(b, v, index, off, .write_mask = nir_component_mask(v->num_components),
                  .align_mul = align, .align_offset = 0);
   b->shader->info.writes_memory = true;
}
void pectin_nir_store_shared(nir_builder *b, value v, value off, uint32_t align)
{
   nir_store_shared(b, v, off, .write_mask = nir_component_mask(v->num_components),
                    .align_mul = align, .align_offset = 0);
}
void pectin_nir_store_global(nir_builder *b, value v, value addr, uint32_t align)
{
   nir_store_global_2x32(b, v, addr, .write_mask = nir_component_mask(v->num_components),
                         .align_mul = align, .align_offset = 0);
   b->shader->info.writes_memory = true;
}

/* Generated Mesa builders used by nir/atomic.rs. */
_Static_assert(nir_atomic_op_iadd == 0 && nir_atomic_op_imin == 2 && nir_atomic_op_umin == 3 &&
               nir_atomic_op_imax == 4 && nir_atomic_op_umax == 5 && nir_atomic_op_iand == 6 &&
               nir_atomic_op_ior == 7 && nir_atomic_op_ixor == 8 && nir_atomic_op_xchg == 9, "AIR atomic operations");

OP(atomic_shared)(nir_builder *b, value off, value v, uint32_t op)
{
   return nir_shared_atomic(b, 32, off, v, .atomic_op = op);
}
OP(atomic_global)(nir_builder *b, value addr, value v, uint32_t op)
{
   return nir_global_atomic_2x32(b, 32, addr, v, .atomic_op = op);
}
OP(atomic_ssbo)(nir_builder *b, value slot, value off, value v, uint32_t op)
{
   return nir_ssbo_atomic(b, 32, slot, off, v, .atomic_op = op);
}
OP(swap_shared)(nir_builder *b, value off, value expected, value desired)
{
   return nir_shared_atomic_swap(b, 32, off, expected, desired, .atomic_op = nir_atomic_op_cmpxchg);
}
OP(swap_global)(nir_builder *b, value addr, value expected, value desired)
{
   return nir_global_atomic_swap_2x32(b, 32, addr, expected, desired, .atomic_op = nir_atomic_op_cmpxchg);
}
OP(swap_ssbo)(nir_builder *b, value slot, value off, value expected, value desired)
{
   return nir_ssbo_atomic_swap(b, 32, slot, off, expected, desired, .atomic_op = nir_atomic_op_cmpxchg);
}
void pectin_nir_atomic_store_ssbo(nir_builder *b, value v, value slot, value off)
{
   nir_store_ssbo(b, v, slot, off, .write_mask = 1, .align_mul = 4, .align_offset = 0);
}
void pectin_nir_atomic_ssa(nir_builder *b)
{
   NIR_PASS(_, b->shader, nir_lower_vars_to_ssa);
}

#ifdef PECTIN_AIR_NIR_TEST
/* Only the standalone NIR workloads need private builder and blob layouts. */
#include "compiler/nir/nir_serialize.h"
#include "nir_options.h"
#include "util/blob.h"
#include "util/ralloc.h"
#include <stdlib.h>

struct test_shader {
   nir_builder builder;
   struct blob bytes;
   const nir_shader_compiler_options *saved;
   nir_shader_compiler_options more;
};

nir_builder *
pectin_test_simple(const char *name, bool fragment, bool unstructured)
{
   static const nir_shader_compiler_options options = {0};
   struct test_shader *s = calloc(1, sizeof(*s));
   if (!s)
      return NULL;
   mesa_shader_stage stage = fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_COMPUTE;
   s->builder = nir_builder_init_simple_shader(stage, &options, "%s", name);
   s->builder.impl->structured = !unstructured;
   blob_init(&s->bytes);
   return &s->builder;
}

/* The independent AIR image store uses Mesa format values directly. */
_Static_assert(GLSL_SAMPLER_DIM_SUBPASS == 9 &&
               PIPE_FORMAT_R32_UINT == 13 && PIPE_FORMAT_R32G32_UINT == 14 &&
               PIPE_FORMAT_R32G32B32_UINT == 15 && PIPE_FORMAT_R32G32B32A32_UINT == 16 &&
               PIPE_FORMAT_R32G32B32A32_SINT == 20 &&
               PIPE_FORMAT_R32_FLOAT == 21 && PIPE_FORMAT_R32G32_FLOAT == 22 &&
               PIPE_FORMAT_R32G32B32_FLOAT == 23 && PIPE_FORMAT_R32G32B32A32_FLOAT == 24 &&
               PIPE_FORMAT_R16_UINT == 45 && PIPE_FORMAT_R16G16_UINT == 46 &&
               PIPE_FORMAT_R16G16B16_UINT == 47 && PIPE_FORMAT_R16G16B16A16_UINT == 48 &&
               PIPE_FORMAT_R16_FLOAT == 53 && PIPE_FORMAT_R16G16_FLOAT == 54 &&
               PIPE_FORMAT_R16G16B16_FLOAT == 55 && PIPE_FORMAT_R16G16B16A16_FLOAT == 56,
               "AIR fixture image formats");

void
pectin_test_image_store(nir_builder *b, value const *src, uint32_t slot, uint32_t dim,
                        bool array, uint32_t format, uint32_t type)
{
   nir_image_store(b, src[0], src[1], src[2], src[3], src[4],
                   .image_dim = dim, .image_array = array, .format = format, .src_type = type);
   if (slot + 1 > b->shader->info.num_images)
      b->shader->info.num_images = slot + 1;
   b->shader->info.writes_memory = true;
}

/* A secondary arithmetic result must use its resolved shared offset
 * exclusively as source 1 of shared stores. */
size_t
pectin_test_shared_stores(nir_def *offset)
{
   size_t count = 0;
   nir_foreach_use(src, offset) {
      nir_instr *instr = nir_src_use_instr(src);
      if (instr->type != nir_instr_type_intrinsic)
         return SIZE_MAX;
      nir_intrinsic_instr *op = nir_instr_as_intrinsic(instr);
      if (op->intrinsic != nir_intrinsic_store_shared || src != &op->src[1])
         return SIZE_MAX;
      ++count;
   }
   return count;
}

void
pectin_test_color(nir_builder *b, nir_def *rgba)
{
   nir_variable *color = nir_variable_create(b->shader, nir_var_shader_out, glsl_vec4_type(), "color");
   color->data.location = FRAG_RESULT_DATA0;
   nir_store_var(b, color, rgba, 0xf);
}

nir_builder *
pectin_test_compute(const char *name, uint32_t width, nir_shader **root)
{
   struct test_shader *s = calloc(1, sizeof(*s));
   if (!s)
      return NULL;
   s->builder = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &pectin_v3d71_options, "%s", name);
   *root = s->builder.shader;
   if (width) {
      (*root)->info.workgroup_size[0] = width;
      (*root)->info.workgroup_size[1] = (*root)->info.workgroup_size[2] = 1;
   }
   blob_init(&s->bytes);
   return &s->builder;
}

/* Mesa's traversal macros and cursor layout stay on the native side. */
void
pectin_test_replace_loads(nir_builder *b, float x)
{
   nir_foreach_block(block, nir_shader_get_entrypoint(b->shader)) {
      nir_foreach_instr_safe(instr, block) {
         if (instr->type != nir_instr_type_intrinsic)
            continue;
         nir_intrinsic_instr *op = nir_instr_as_intrinsic(instr);
         if (op->intrinsic == nir_intrinsic_load_ssbo) {
            b->cursor = nir_before_instr(instr);
            nir_def_rewrite_uses(&op->def, nir_imm_float(b, x));
         }
      }
   }
}

bool
pectin_test_store_constant(nir_shader *shader, uint64_t *result)
{
   bool constant = false;
   nir_foreach_block(block, nir_shader_get_entrypoint(shader)) {
      nir_foreach_instr(instr, block) {
         if (instr->type != nir_instr_type_intrinsic)
            continue;
         nir_intrinsic_instr *op = nir_instr_as_intrinsic(instr);
         if (op->intrinsic == nir_intrinsic_store_ssbo) {
            constant = nir_src_is_const(op->src[0]);
            if (constant)
               *result = nir_src_as_uint(op->src[0]);
         }
      }
   }
   return constant;
}

void
pectin_test_dump(nir_shader *shader)
{
   nir_print_shader(shader, stderr);
}

nir_variable *
pectin_test_array(nir_builder *b)
{
   return nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), 8, 0), "private");
}

void
pectin_test_store(nir_builder *b, nir_variable *array, value index, value tid, value read, value zero)
{
   nir_store_array_var(b, array, index, tid, 1);
   value loaded = nir_load_array_var(b, array, read);
   /* Preserve the original shader info. The translator also sets writes_memory. */
   nir_store_ssbo(b, loaded, zero, zero, .align_mul = 4);
}

nir_builder *
pectin_test_clone(nir_builder *b, nir_shader **port)
{
   struct test_shader *s = calloc(1, sizeof(*s));
   if (!s)
      return NULL;
   *port = nir_shader_clone(NULL, b->shader);
   s->builder = nir_builder_create(nir_shader_get_entrypoint(*port));
   blob_init(&s->bytes);
   nir_validate_shader(b->shader, "before private array unrolling");
   return &s->builder;
}

/* The reference borrows one option copy across every cleanup and unroll pass. */
void
pectin_test_limit(nir_builder *b, unsigned limit)
{
   struct test_shader *s = (struct test_shader *)b;
   if (limit) {
      s->saved = b->shader->options;
      s->more = *s->saved;
      s->more.max_unroll_iterations = limit;
      b->shader->options = &s->more;
   } else {
      b->shader->options = s->saved;
   }
}

bool
pectin_test_v3d_options(nir_builder *b)
{
   return b->shader->options == &pectin_v3d71_options;
}

uint32_t
pectin_test_set_flags(nir_builder *b, bool preserve)
{
   b->fp_math_ctrl = preserve ? nir_fp_preserve_nan | nir_fp_preserve_inf : nir_fp_fast_math;
   return b->fp_math_ctrl;
}

uint32_t
pectin_test_flags(nir_builder *b)
{
   return b->fp_math_ctrl;
}

const void *
pectin_test_serialize(nir_builder *b, const char *op, bool lower_gotos, size_t *length)
{
   /* The standalone lowering tests follow the multi-block path. The AIR
    * reflection comparison takes a snapshot before any lowering passes. */
   if (lower_gotos && !b->impl->structured) {
      nir_goto(b, b->impl->end_block);
      nir_lower_goto_ifs(b->shader);
      nir_lower_vars_to_ssa(b->shader);
   }
   if (op)
      nir_validate_shader(b->shader, op);
   struct blob *bytes = &((struct test_shader *)b)->bytes;
   nir_serialize(bytes, b->shader, false);
   *length = bytes->size;
   return bytes->out_of_memory ? NULL : bytes->data;
}

void
pectin_test_finish(nir_builder *b)
{
   struct test_shader *s = (struct test_shader *)b;
   ralloc_free(b->shader);
   blob_finish(&s->bytes);
   free(s);
}
#endif

#ifdef PECTIN_AIR_MODULE_TEST
/* Borrow matching nodes in Mesa's function, block and instruction order.
 * Passing NULL counts nodes. A bounded read returns capacity + 1 on overflow. */
size_t
pectin_test_instructions(nir_shader *shader, bool textures, void **out, size_t capacity)
{
   size_t n = 0;
   nir_foreach_function_impl(impl, shader) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            void *node;
            if (textures) {
               if (instr->type != nir_instr_type_tex)
                  continue;
               node = nir_instr_as_tex(instr);
            } else {
               if (instr->type != nir_instr_type_intrinsic)
                  continue;
               nir_intrinsic_instr *op = nir_instr_as_intrinsic(instr);
               if (op->intrinsic != nir_intrinsic_store_ssbo)
                  continue;
               node = op;
            }
            if (out) {
               if (n == capacity)
                  return n + 1;
               out[n] = node;
            }
            n++;
         }
      }
   }
   return n;
}

uint32_t
pectin_test_texture_op(nir_tex_instr *tex)
{
   return tex->op;
}

nir_def *
pectin_test_texture_source(nir_tex_instr *tex, uint32_t type)
{
   int i = nir_tex_instr_src_index(tex, (nir_tex_src_type)type);
   return i < 0 ? NULL : tex->src[i].src.ssa;
}

nir_def *
pectin_test_stored_value(nir_intrinsic_instr *store)
{
   return store->src[0].ssa;
}

bool
pectin_test_constant(nir_def *def, uint32_t component, uint64_t *result)
{
   nir_scalar s = nir_scalar_resolved(def, component);
   if (!nir_scalar_is_const(s))
      return false;
   *result = nir_scalar_as_uint(s);
   return true;
}

/* Resolve the first stored component to its buffer load. Return both
 * addresses in bytes and the source component for the Rust comparison. */
bool
pectin_test_buffer_access(nir_intrinsic_instr *store, uint64_t address[5])
{
   if (!nir_src_is_const(store->src[1]) || !nir_src_is_const(store->src[2]))
      return false;
   nir_scalar from = nir_scalar_resolved(store->src[0].ssa, 0);
   if (nir_def_instr(from.def)->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *load = nir_instr_as_intrinsic(nir_def_instr(from.def));
   if ((load->intrinsic != nir_intrinsic_load_ubo && load->intrinsic != nir_intrinsic_load_ssbo) ||
       !nir_src_is_const(load->src[0]) || !nir_src_is_const(load->src[1]))
      return false;
   address[0] = nir_src_as_uint(store->src[1]);
   address[1] = nir_src_as_uint(store->src[2]);
   address[2] = nir_src_as_uint(load->src[0]);
   address[3] = nir_src_as_uint(load->src[1]);
   address[4] = from.comp;
   return true;
}
#endif
