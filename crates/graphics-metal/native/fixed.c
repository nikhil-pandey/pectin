/* Mesa's private V3D compiler keys, NIR passes and program metadata.
 * Adapted from graphics/metal/shaders/compile.cpp at fa7c578. */
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include "bindings.h"
#include "compiler/nir/nir_builder.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"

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
 * matches the builder in nir.c. The program owns both uniform arrays. */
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
