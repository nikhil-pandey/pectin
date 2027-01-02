#if defined(PECTIN_FIXED_TEST) || defined(PECTIN_FIXED_SCENE)
/* The fixed renderer emits Mesa packets in static inline functions. Publish
 * their actual addresses and check the records borrowed by the Rust workload. */
#include <IOKit/IOKitLib.h>
#ifdef PECTIN_FIXED_TEST
#include <CommonCrypto/CommonDigest.h>
#include <math.h>

extern __typeof__(IOConnectCallMethod) pectin_test_method;
extern __typeof__(IOConnectCallScalarMethod) pectin_test_scalar;
extern __typeof__(IOConnectMapMemory64) pectin_test_map;
#define IOConnectCallMethod pectin_test_method
#define IOConnectCallScalarMethod pectin_test_scalar
#define IOConnectMapMemory64 pectin_test_map
#include "desktop_gpu.h"
#include "encoder/mesh.h"
#include "renderer/compute.h"
#include "renderer/texture.h"
#include "../../../graphics/compiler/bc67.h"
#include "../../../graphics/compiler/pvrtc.h"

/* The Metal kernels include these same decoders. The host records below
 * are borrowed only while the Rust workload calls the inline functions. */
_Static_assert(sizeof(BcBlock) == 132 && _Alignof(BcBlock) == 4 && offsetof(BcBlock, kind) == 128, "BC block");
_Static_assert(sizeof(PvrtcImage) == 16 && _Alignof(PvrtcImage) == 4 && offsetof(PvrtcImage, rows) == 4 &&
               offsetof(PvrtcImage, pitch) == 8 && offsetof(PvrtcImage, wide) == 12, "PVRTC image");
typedef struct V3D71_VIEWPORT_OFFSET TestViewport;
typedef struct V3D71_SAMPLER_STATE TestSampler;
_Static_assert(V3D71_VIEWPORT_OFFSET_length == 9 && sizeof(TestViewport) == 20 && _Alignof(TestViewport) == 4 &&
               offsetof(TestViewport, coarse_y) == 4 && offsetof(TestViewport, fine_y) == 8 &&
               offsetof(TestViewport, coarse_x) == 12 && offsetof(TestViewport, fine_x) == 16, "viewport");
_Static_assert(V3D71_SAMPLER_STATE_length == 24 && sizeof(TestSampler) == 64 && _Alignof(TestSampler) == 4 &&
               offsetof(TestSampler, border_color_word_3) == 0 && offsetof(TestSampler, fixed_bias) == 40 &&
               offsetof(TestSampler, max_level_of_detail) == 44 &&
               offsetof(TestSampler, min_level_of_detail) == 48, "sampler");
const TestViewport pectin_test_viewport_header = { V3D71_VIEWPORT_OFFSET_header };
#define ENCODER(name, function) __typeof__(&function) const pectin_test_##name = function
ENCODER(viewport_pack, V3D71_VIEWPORT_OFFSET_pack);
ENCODER(sampler_pack, V3D71_SAMPLER_STATE_pack);
ENCODER(fui, fui);
ENCODER(uint, util_bitpack_uint);
ENCODER(sint, util_bitpack_sint);
ENCODER(ufixed, util_bitpack_ufixed);
ENCODER(bc6_open, bc6_open);
ENCODER(bc7_open, bc7_open);
ENCODER(bc_texel, bc_texel);
ENCODER(pvrtc_texel, pvrtc_texel);
#undef ENCODER

/* Display maps reuse memory types across mode changes. Keep these three
 * methods separate from the resource client's buffer allocations. */
#undef IOConnectCallScalarMethod
#undef IOConnectMapMemory64
extern __typeof__(IOConnectCallScalarMethod) pectin_test_display_query;
extern __typeof__(IOConnectMapMemory64) pectin_test_display_acquire;
extern __typeof__(IOConnectUnmapMemory64) pectin_test_display_release;
#define IOConnectCallScalarMethod pectin_test_display_query
#define IOConnectMapMemory64 pectin_test_display_acquire
#define IOConnectUnmapMemory64 pectin_test_display_release
#include "renderer/display.h"
#else
#include "renderer/geometry.h"
#include "renderer/pass.h"
#include "renderer/texture.h"
_Static_assert(PECTIN_GPU_INFO == 0 && PECTIN_SYNC_BUFFER == 7 && PECTIN_SUBMIT_TFU == 4, "scene methods");
_Static_assert(PECTIN_QUAD_BGRA == 1 && PECTIN_QUAD_HALF == 2 && PECTIN_QUAD_XR == 3 && PECTIN_QUAD_MASK == 4,
               "scene pipeline indices");
#endif

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(Pectin##type) == bytes && _Alignof(Pectin##type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(Pectin##type, field) == offset, #type "." #field)

LAYOUT(GpuBuffer, 24, 8);
FIELD(GpuBuffer, gpuVa, 4);
FIELD(GpuBuffer, size, 8);
FIELD(GpuBuffer, cpu, 16);
LAYOUT(CommandStream, 24, 8);
FIELD(CommandStream, cur, 8);
FIELD(CommandStream, gpuBase, 16);
FIELD(CommandStream, cap, 20);
LAYOUT(RenderPass, 224, 8);
FIELD(RenderPass, binning, 40);
FIELD(RenderPass, rendering, 64);
FIELD(RenderPass, indirect_bytes, 88);
FIELD(RenderPass, vertex_bytes, 92);
FIELD(RenderPass, dependencies, 96);
FIELD(RenderPass, dependency_count, 208);
FIELD(RenderPass, draws, 212);
FIELD(RenderPass, active, 216);
LAYOUT(Renderer, 432, 8);
FIELD(Renderer, initialized, 4);
FIELD(Renderer, draw_index_record, 5);
FIELD(Renderer, programs, 8);
FIELD(Renderer, tiles, 32);
FIELD(Renderer, tile_state, 56);
FIELD(Renderer, binning, 80);
FIELD(Renderer, rendering, 104);
FIELD(Renderer, indirect, 128);
FIELD(Renderer, vertices, 152);
FIELD(Renderer, pass, 176);
FIELD(Renderer, stats.dispatches, 416);
FIELD(Renderer, stats.microseconds, 424);
LAYOUT(Bindings, 24, 8);
FIELD(Bindings, storage, 8);
LAYOUT(Draw, 80, 8);
FIELD(Draw, layout, 8);
FIELD(Draw, vertex, 16);
FIELD(Draw, limit, 20);
FIELD(Draw, first, 24);
FIELD(Draw, count, 28);
FIELD(Draw, index, 32);
FIELD(Draw, index_bytes, 36);
FIELD(Draw, index_width, 40);
FIELD(Draw, bindings, 48);
FIELD(Draw, cull, 72);
FIELD(Draw, depth, 73);
FIELD(Draw, write_depth, 74);
FIELD(Draw, blend, 76);
LAYOUT(GpuInfo, 136, 8);
FIELD(GpuInfo, ver, 28);
FIELD(GpuInfo, iprev, 32);
FIELD(GpuInfo, fb_blits, 104);
#ifdef PECTIN_FIXED_TEST
LAYOUT(MeshInput, 180, 4);
FIELD(MeshInput, has_uv, 176);
FIELD(MeshUniforms, model, 64);
FIELD(MeshUniforms, lightDir, 128);
FIELD(MeshUniforms, camPos, 144);
LAYOUT(DesktopPass, 24, 8);
FIELD(DesktopPass, active, 8);
FIELD(DesktopPass, elapsed, 16);
LAYOUT(DesktopInput, 28, 4);
FIELD(DesktopInput, alpha_offset, 4);
FIELD(DesktopInput, constants, 8);
LAYOUT(ClearState, 56, 8);
FIELD(ClearState, tiles, 24);
FIELD(ClearState, disabled, 48);
LAYOUT(Upload, 4, 2);
FIELD(Upload, count, 2);
LAYOUT(Display, 80, 8);
FIELD(Display, index, 0);
FIELD(Display, mode, 8);
FIELD(Display, cpu, 40);
FIELD(Display, handle, 56);
FIELD(Display, gpuVa, 60);
FIELD(Display, flipState, 64);
FIELD(Display, nextCheck, 72);
_Static_assert(PectinDisplayRetry == 0 && PectinDisplayCurrent == 1 && PectinDisplayReplaced == 2,
               "display change");
_Static_assert(PECTIN_FRAMEBUFFER_INFO == 9 && PECTIN_FRAMEBUFFER_VA == 10 &&
               PECTIN_FB_PRIMARY == 0xfb00 && PECTIN_FB_BACK == PECTIN_FB_PRIMARY + 1 &&
               PECTIN_FB_SECOND == PECTIN_FB_PRIMARY + 2 && PECTIN_FB_SECOND_BACK == PECTIN_FB_PRIMARY + 3,
               "display memory types");
_Static_assert(sizeof(pectin_uploads) / sizeof(*pectin_uploads) == 29, "resident programs");
_Static_assert(sizeof(CC_LONG) == 4 && CC_SHA256_DIGEST_LENGTH == 32, "CommonCrypto SHA-256");
#endif
_Static_assert(kIOMapAnywhere == 1 && PECTIN_SUBMIT_CL == 5 && PECTIN_SUBMIT_BATCH == 11, "user client");
_Static_assert(PECTIN_QUAD_SOLID == 0 && PECTIN_QUAD_SAMPLER == 5 && PECTIN_MESH_LIT == 6 &&
               PECTIN_MESH_TEXTURE == 7 && PECTIN_MESH_SAMPLER == 8 && PECTIN_PIPELINE_COUNT == 9,
               "fixed shader slots");

#define ENTRY(name) __typeof__(&pectin_##name) const pectin_test_##name = pectin_##name
ENTRY(draw);
ENTRY(sampler);
ENTRY(begin_pass);
ENTRY(clip);
ENTRY(draw_quad);
ENTRY(initialize);
#ifdef PECTIN_FIXED_SCENE
ENTRY(allocate);
ENTRY(end_pass);
#else
ENTRY(shader_state);
ENTRY(batch);
ENTRY(mesh_input);
ENTRY(stage_mesh);
ENTRY(desktop_input);
ENTRY(desktop_draw);
ENTRY(desktop_flush);
ENTRY(upload_programs);
ENTRY(import);
ENTRY(compute);
ENTRY(clear);
ENTRY(refresh_display);
ENTRY(display_back);

const PectinUpload *const pectin_test_uploads = pectin_uploads;
const uint8_t *const pectin_test_code = (const uint8_t *)pectin_code;
const size_t pectin_test_code_bytes = sizeof(pectin_code);

/* Generated program records and uniform table for the host workload. */
_Static_assert(sizeof(PectinProgram) == 22 && _Alignof(PectinProgram) == 2 &&
               offsetof(PectinProgram, first_uniform) == 2 && offsetof(PectinProgram, uniform_count) == 4,
               "generated uniform ranges");
const PectinProgram *const pectin_test_saxpy = &pectin_cs_saxpy_f32;
const PectinUniform *const pectin_test_bindings = pectin_bindings;
const size_t pectin_test_entries = sizeof(pectin_bindings) / sizeof(*pectin_bindings);

#endif

#else
/* Mesa's private V3D compiler keys, NIR passes and program metadata.
 * Adapted from graphics/metal/shaders/compile.cpp at fa7c578. */
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include "bindings.h"
#include "compiler/nir/nir_builder.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "nir_options.h"

/* Mesa 26.3.2 helpers for src/nir.rs. Adapted from
 * graphics/metal/shaders/recipes.hpp at fa7c578.
 * Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt. */
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 &&
               offsetof(nir_builder, shader) == 24, "NIR builder");
_Static_assert(sizeof(nir_shader) >= 384 && _Alignof(nir_shader) == 8 &&
               offsetof(nir_shader, info.num_ubos) == 117 && sizeof(((nir_shader *)0)->info.num_ubos) == 1 &&
               offsetof(nir_shader, info.num_ssbos) == 119 && sizeof(((nir_shader *)0)->info.num_ssbos) == 1 &&
               offsetof(nir_shader, info.workgroup_size) == 376 &&
               sizeof(((nir_shader *)0)->info.workgroup_size) == 6, "NIR shader prefix");
_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 &&
               offsetof(nir_def, num_components) == 20 && sizeof(((nir_def *)0)->num_components) == 1,
               "NIR definition");
_Static_assert(sizeof(mesa_shader_stage) == 4 && MESA_SHADER_VERTEX == 0 &&
               MESA_SHADER_FRAGMENT == 4 && MESA_SHADER_COMPUTE == 5, "NIR stage");
_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_in == (1 << 2) &&
               nir_var_shader_out == (1 << 3), "NIR variable mode");
_Static_assert(VERT_ATTRIB_GENERIC0 == 15 && VARYING_SLOT_POS == 0 && VARYING_SLOT_VAR0 == 32 &&
               VARYING_SLOT_VAR1 == 33 && VARYING_SLOT_VAR2 == 34 && FRAG_RESULT_DATA0 == 4, "NIR slots");
const nir_shader_compiler_options *const pectin_recipe_options = &pectin_v3d71_options;

/* Use the generated opcode IDs with nir_build_alu1..4. */
_Static_assert(sizeof(nir_op) == 4, "NIR opcode");
#define OPCODE(name) const uint32_t pectin_recipe_op_##name = nir_op_##name
OPCODE(vec2); OPCODE(vec3); OPCODE(vec4);
OPCODE(f2i32); OPCODE(ffloor); OPCODE(frsq); OPCODE(fsat); OPCODE(u2f32); OPCODE(unpack_half_2x16);
OPCODE(fadd); OPCODE(fdot3); OPCODE(feq); OPCODE(flt); OPCODE(fmax); OPCODE(fmin); OPCODE(fmul);
OPCODE(fpow); OPCODE(fsub); OPCODE(iadd); OPCODE(imax); OPCODE(imin); OPCODE(imul); OPCODE(ult);
OPCODE(ushr); OPCODE(bcsel); OPCODE(flrp);
#undef OPCODE

#define BUILDER(name) __typeof__(&nir_##name) const pectin_recipe_##name = nir_##name
BUILDER(load_var); BUILDER(store_var); BUILDER(channel); BUILDER(load_global_invocation_id);
BUILDER(imm_vec4); BUILDER(imm_float); BUILDER(imm_int); BUILDER(fmul_imm);
BUILDER(iadd_imm); BUILDER(iand_imm); BUILDER(ine_imm); BUILDER(ishl_imm); BUILDER(ushr_imm);
BUILDER(tex_src_for_ssa);
#undef BUILDER

_Static_assert(offsetof(nir_variable, data) == 32 && _Alignof(nir_variable) == 8 &&
               offsetof(nir_variable, data.location) == 68 && sizeof(((nir_variable *)0)->data.location) == 4 &&
               offsetof(nir_variable, data.driver_location) == 76 &&
               sizeof(((nir_variable *)0)->data.driver_location) == 4 && INTERP_MODE_SMOOTH == 1,
               "NIR variable location and interpolation");

_Static_assert(nir_texop_tex == 0 && GLSL_SAMPLER_DIM_2D == 1 && nir_type_float32 == 160 &&
               nir_tex_src_coord == 0 && sizeof(nir_tex_src_type) == 4 &&
               sizeof(nir_tex_src) == 40 && _Alignof(nir_tex_src) == 8, "NIR texture source");
_Static_assert(sizeof(nir_tex_instr) == 136 && _Alignof(nir_tex_instr) == 8 &&
               offsetof(nir_tex_instr, instr) == 0 && offsetof(nir_tex_instr, def) == 32 &&
               offsetof(nir_tex_instr, sampler_dim) == 56 && sizeof(enum glsl_sampler_dim) == 4 &&
               offsetof(nir_tex_instr, dest_type) == 60 && sizeof(nir_alu_type) == 1 &&
               offsetof(nir_tex_instr, op) == 64 && sizeof(nir_texop) == 4 &&
               offsetof(nir_tex_instr, src) == 72 && offsetof(nir_tex_instr, coord_components) == 84 &&
               sizeof(((nir_tex_instr *)0)->coord_components) == 4, "NIR texture instruction");

/* Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py. */
#define BUILD(name) __typeof__(&_nir_build_##name) const pectin_recipe_##name = _nir_build_##name
#define RECORD(name, bytes) \
   (sizeof(struct _nir_##name##_indices) == (bytes) && _Alignof(struct _nir_##name##_indices) == 4 && \
    offsetof(struct _nir_##name##_indices, _) == 0)
#define FIELD(name, field, byte) (offsetof(struct _nir_##name##_indices, field) == (byte))
_Static_assert(sizeof(enum gl_access_qualifier) == 4 &&
               RECORD(load_ubo, 24) && FIELD(load_ubo, access, 4) && FIELD(load_ubo, align_mul, 8) &&
               FIELD(load_ubo, align_offset, 12) && FIELD(load_ubo, range_base, 16) && FIELD(load_ubo, range, 20) &&
               RECORD(load_ssbo, 20) && FIELD(load_ssbo, access, 4) && FIELD(load_ssbo, align_mul, 8) &&
               FIELD(load_ssbo, align_offset, 12) && FIELD(load_ssbo, offset_shift, 16) &&
               RECORD(store_ssbo, 24) && FIELD(store_ssbo, write_mask, 4) && FIELD(store_ssbo, access, 8) &&
               FIELD(store_ssbo, align_mul, 12) && FIELD(store_ssbo, align_offset, 16) &&
               FIELD(store_ssbo, offset_shift, 20), "NIR memory indices");
BUILD(load_ubo);
BUILD(load_ssbo);
BUILD(store_ssbo);
#undef FIELD
#undef RECORD
#undef BUILD

/* The tool accepts only the named Mesa uniforms. Check both sides of the
 * translation in src/link.rs so renumbering cannot change a pin. */
_Static_assert(sizeof(enum quniform_contents) == 4, "uniform kind");
#define CHECK_BINDING(kind, binding, value) \
   _Static_assert(QUNIFORM_##kind == value && PECTIN_##binding == value, #kind)
CHECK_BINDING(CONSTANT, LITERAL, 0);
CHECK_BINDING(VIEWPORT_X_SCALE, VIEWPORT_X_SCALE, 2);
CHECK_BINDING(VIEWPORT_Y_SCALE, VIEWPORT_Y_SCALE, 3);
CHECK_BINDING(VIEWPORT_Z_OFFSET, VIEWPORT_Z_OFFSET, 4);
CHECK_BINDING(VIEWPORT_Z_SCALE, VIEWPORT_Z_SCALE, 5);
CHECK_BINDING(TMU_CONFIG_P0, TMU_CONFIG_P0, 6);
CHECK_BINDING(TMU_CONFIG_P1, TMU_CONFIG_P1, 7);
CHECK_BINDING(SSBO_OFFSET, SSBO_OFFSET, 19);
CHECK_BINDING(WORK_GROUP_BASE, WORK_GROUP_BASE, 29);
CHECK_BINDING(INLINE_UBO_0, INLINE_UBO, 37);
#undef CHECK_BINDING

/* Corresponds to Key and Data in src/nir/compiler.rs. Stage order also
 * matches src/nir.rs. The program owns both uniform arrays. */
enum { FIXED_VERTEX, FIXED_FRAGMENT, FIXED_COMPUTE };
struct key {
   const struct v3d_fs_prog_data *linked;
   unsigned stage;
   int id;
   uint8_t cbufs, swap_rb;
   bool last_geometry, coord;
   uint32_t logicop;
};
_Static_assert(PIPE_LOGICOP_COPY == 12 && offsetof(struct key, logicop) == 20, "logic operation");
_Static_assert(sizeof(struct key) == 24 && _Alignof(struct key) == 8, "key layout");
_Static_assert(offsetof(struct key, stage) == 8 && offsetof(struct key, id) == 12 &&
               offsetof(struct key, cbufs) == 16 && offsetof(struct key, coord) == 19, "key offsets");

struct program {
   struct v3d_prog_data *info;
   uint64_t *words;
   const enum quniform_contents *kinds;
   const uint32_t *values;
   uint32_t bytes, uniforms;
   uint32_t threads, single_seg, input, output, as, ve;
   uint32_t inputs, writes_z, disable_ez, center_w, wait, implicit;
   uint32_t attributes[4];
   bool separate_segments;
};
_Static_assert(sizeof(struct program) == 112 && _Alignof(struct program) == 8, "program layout");
_Static_assert(offsetof(struct program, words) == 8 && offsetof(struct program, kinds) == 16 &&
               offsetof(struct program, values) == 24 && offsetof(struct program, bytes) == 32 &&
               offsetof(struct program, uniforms) == 36 && offsetof(struct program, threads) == 40 &&
               offsetof(struct program, attributes) == 88 && offsetof(struct program, separate_segments) == 104,
               "program offsets");

static unsigned slots(const struct glsl_type *type, bool bindless)
{
   return glsl_count_attribute_slots(type, false);
}

static void log_message(const char *message, void *data)
{
   fprintf(stderr, "%s\n", message);
}

void pectin_fixed_compile(const struct v3d_compiler *compiler, nir_builder *builder,
                          const struct key *key, struct program *out)
{
   nir_shader *nir = builder->shader;
   struct v3d_key compute = {0};
   struct v3d_fs_key color = {
      .logicop_func = key->logicop, .cbufs = key->cbufs, .swap_color_rb = key->swap_rb,
   };
   struct v3d_vs_key geometry = {
      .base.is_last_geometry_stage = key->last_geometry, .is_coord = key->coord,
   };
   struct v3d_key *keys[] = {
      [FIXED_VERTEX] = &geometry.base, [FIXED_FRAGMENT] = &color.base, [FIXED_COMPUTE] = &compute,
   };
   if (key->stage >= ARRAY_SIZE(keys))
      abort();
   if (key->linked) {
      geometry.num_used_outputs = key->linked->num_inputs;
      for (unsigned i = 0; i < key->linked->num_inputs; ++i)
         geometry.used_outputs[i] = key->linked->input_slots[i];
   }
   NIR_PASS(_, nir, nir_lower_vars_to_ssa);
   NIR_PASS(_, nir, nir_lower_system_values);
   if (key->stage == FIXED_FRAGMENT)
      NIR_PASS(_, nir, nir_lower_io, nir_var_shader_in | nir_var_shader_out, slots, 0);
   NIR_PASS(_, nir, nir_opt_copy_prop);
   NIR_PASS(_, nir, nir_opt_dce);
   nir_shader_gather_info(nir, nir_shader_get_entrypoint(nir));
   out->words = v3d_compile(compiler, keys[key->stage], &out->info, nir, log_message, NULL,
                            key->id, 0, &out->bytes);
   ralloc_free(nir);
   if (!out->info)
      return;
   out->kinds = out->info->uniforms.contents;
   out->values = out->info->uniforms.data;
   out->uniforms = out->info->uniforms.count;
   out->threads = out->info->threads;
   out->single_seg = out->info->single_seg;
   if (key->stage == FIXED_FRAGMENT) {
      const struct v3d_fs_prog_data *fs = (const struct v3d_fs_prog_data *)out->info;
      out->inputs = fs->num_inputs;
      out->writes_z = fs->writes_z;
      out->disable_ez = fs->disable_ez;
      out->center_w = fs->uses_center_w;
      out->wait = fs->lock_scoreboard_on_first_thrsw;
      out->implicit = fs->uses_implicit_point_line_varyings;
   }
}

static void vertex_data(struct program *out, const struct v3d_vs_prog_data *vs,
                        const struct vpm_config *config)
{
   out->separate_segments = vs->separate_segments;
   out->input = vs->vpm_input_size;
   out->output = vs->vpm_output_size;
   out->as = config->As;
   out->ve = config->Ve;
   for (unsigned i = 0; i < 4; ++i)
      out->attributes[i] = vs->vattr_sizes[i];
}

bool pectin_fixed_layout(struct v3d_device_info *device, struct program *coord, struct program *vertex)
{
   struct v3d_vs_prog_data *cs = (struct v3d_vs_prog_data *)coord->info;
   struct v3d_vs_prog_data *vs = (struct v3d_vs_prog_data *)vertex->info;
   struct vpm_config bin = {0}, render = {0};
   if (!v3d_compute_vpm_config(device, cs, vs, NULL, NULL, &bin, &render))
      return false;
   vertex_data(coord, cs, &bin);
   vertex_data(vertex, vs, &render);
   return true;
}

extern bool pectin_fixed_programs(struct v3d_device_info *);

int main(void)
{
   struct v3d_device_info device = {
      .ver = 71, .rev = 7, .compat_rev = 7, .qpu_count = 16, .vpm_size = 16384,
      .clipper_xy_granularity = 64, .cle_readahead = 1024, .page_size = 4096,
   };
   return pectin_fixed_programs(&device) ? 0 : 1;
}
#endif
