/* Mesa's private V3D compiler keys, program metadata and allocation APIs.
 * Adapted from graphics/metal/shaders/compile.cpp at fa7c578. */
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include "bindings.h"
#include "compiler/nir/nir_builder.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"

struct compiler {
   struct v3d_device_info device;
   const struct v3d_compiler *backend;
};

/* Corresponds to Data in src/nir/compiler.rs. Keep the state fields in
 * descriptor order for the linker in src/link.rs. */
struct program {
   struct v3d_prog_data *info;
   uint64_t *words;
   uint32_t bytes, uniforms;
   uint32_t threads, single_seg, input, output, as, ve;
   uint32_t inputs, writes_z, disable_ez, center_w, wait, implicit;
   uint32_t attributes[4];
};
_Static_assert(sizeof(struct program) == 88 && _Alignof(struct program) == 8, "program layout");
_Static_assert(offsetof(struct program, words) == 8 && offsetof(struct program, bytes) == 16 &&
               offsetof(struct program, uniforms) == 20 && offsetof(struct program, threads) == 24 &&
               offsetof(struct program, attributes) == 72, "program offsets");

/* Never persist Mesa's private enum values directly in the program manifest. */
static unsigned binding(enum quniform_contents kind)
{
   switch (kind) {
   case QUNIFORM_CONSTANT: return PECTIN_LITERAL;
   case QUNIFORM_VIEWPORT_X_SCALE: return PECTIN_VIEWPORT_X_SCALE;
   case QUNIFORM_VIEWPORT_Y_SCALE: return PECTIN_VIEWPORT_Y_SCALE;
   case QUNIFORM_VIEWPORT_Z_SCALE: return PECTIN_VIEWPORT_Z_SCALE;
   case QUNIFORM_VIEWPORT_Z_OFFSET: return PECTIN_VIEWPORT_Z_OFFSET;
   case QUNIFORM_SSBO_OFFSET: return PECTIN_SSBO_OFFSET;
   case QUNIFORM_TMU_CONFIG_P0: return PECTIN_TMU_CONFIG_P0;
   case QUNIFORM_TMU_CONFIG_P1: return PECTIN_TMU_CONFIG_P1;
   case QUNIFORM_WORK_GROUP_BASE: return PECTIN_WORK_GROUP_BASE;
   case QUNIFORM_INLINE_UBO_0: return PECTIN_INLINE_UBO;
   default:
      fprintf(stderr, "Unsupported built-in uniform %d\n", kind);
      exit(1);
   }
}

unsigned pectin_fixed_uniform(const struct program *p, unsigned i, uint32_t *value)
{
   *value = p->info->uniforms.data[i];
   return binding(p->info->uniforms.contents[i]);
}

static unsigned slots(const struct glsl_type *type, bool bindless)
{
   return glsl_count_attribute_slots(type, false);
}

static void log_message(const char *message, void *data)
{
   fprintf(stderr, "%s\n", message);
}

void pectin_fixed_compile(struct compiler *compiler, nir_builder *builder,
                          const struct v3d_fs_prog_data *linked, struct program *out)
{
   nir_shader *nir = builder->shader;
   const mesa_shader_stage stage = nir->info.stage;
   struct v3d_key compute = {0};
   struct v3d_fs_key color = {0};
   struct v3d_vs_key geometry = {0};
   struct v3d_key *key = &compute;
   if (stage == MESA_SHADER_FRAGMENT) {
      color.logicop_func = PIPE_LOGICOP_COPY;
      color.cbufs = color.swap_color_rb = 1;
      key = &color.base;
   } else if (stage == MESA_SHADER_VERTEX) {
      geometry.base.is_last_geometry_stage = true;
      geometry.is_coord = !linked;
      if (linked) {
         geometry.num_used_outputs = linked->num_inputs;
         for (unsigned i = 0; i < linked->num_inputs; ++i)
            geometry.used_outputs[i] = linked->input_slots[i];
      }
      key = &geometry.base;
   }
   NIR_PASS(_, nir, nir_lower_vars_to_ssa);
   NIR_PASS(_, nir, nir_lower_system_values);
   if (stage == MESA_SHADER_FRAGMENT)
      NIR_PASS(_, nir, nir_lower_io, nir_var_shader_in | nir_var_shader_out, slots, 0);
   NIR_PASS(_, nir, nir_opt_copy_prop);
   NIR_PASS(_, nir, nir_opt_dce);
   nir_shader_gather_info(nir, nir_shader_get_entrypoint(nir));
   out->words = v3d_compile(compiler->backend, key, &out->info, nir, log_message, NULL,
                            linked ? 2 : 1, 0, &out->bytes);
   ralloc_free(nir);
   if (!out->info)
      return;
   out->uniforms = out->info->uniforms.count;
   out->threads = out->info->threads;
   out->single_seg = out->info->single_seg;
   out->as = out->ve = 1;
   if (stage == MESA_SHADER_FRAGMENT) {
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
   out->input = vs->separate_segments ? vs->vpm_input_size : 0;
   out->output = vs->vpm_output_size;
   out->as = config->As;
   out->ve = config->Ve;
   for (unsigned i = 0; i < 4; ++i)
      out->attributes[i] = vs->vattr_sizes[i];
}

bool pectin_fixed_layout(struct compiler *compiler, struct program *coord, struct program *vertex)
{
   struct v3d_vs_prog_data *cs = (struct v3d_vs_prog_data *)coord->info;
   struct v3d_vs_prog_data *vs = (struct v3d_vs_prog_data *)vertex->info;
   struct vpm_config bin = {0}, render = {0};
   if (!v3d_compute_vpm_config(&compiler->device, cs, vs, NULL, NULL, &bin, &render))
      return false;
   vertex_data(coord, cs, &bin);
   vertex_data(vertex, vs, &render);
   return true;
}

void pectin_fixed_release(struct program *program)
{
   free(program->words);
   ralloc_free(program->info);
}

extern bool pectin_fixed_programs(struct compiler *);

void pectin_fixed_finish(struct compiler *compiler)
{
   v3d_compiler_free(compiler->backend);
   glsl_type_singleton_decref();
}

int main(void)
{
   struct compiler compiler = {
      .device = {
         .ver = 71, .rev = 7, .compat_rev = 7, .qpu_count = 16, .vpm_size = 16384,
         .clipper_xy_granularity = 64, .cle_readahead = 1024, .page_size = 4096,
      },
   };
   glsl_type_singleton_init_or_ref();
   compiler.backend = v3d_compiler_init(&compiler.device, 4);
   if (!compiler.backend)
      return 1;
   /* Rust finishes the compiler before it publishes a linked header. */
   return pectin_fixed_programs(&compiler) ? 0 : 1;
}
