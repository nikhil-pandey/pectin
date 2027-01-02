/* Check generated control flow and register-bound values before subsequent
 * V3D optimization. The Rust partial-group workload also executes the lowered NIR. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "barrier_reference.inc"
#include "coarsen_reference.inc"
#include "uneven_reference.inc"

enum scenario {
   IDS, PACKED_HALF, MANY_VALUES, PREFIX, ESCAPE, NESTED_PREFIX, TWO_SIDED, PHI, LOOP,
   LOOP_PHI, ORDINARY_LOOP, IMAGEBLOCK, SCOPE_NONE_ONLY, MANY_PHIS, NESTED_BARRIER, INDIRECT_LOCAL, COUNT,
};

static void
save(nir_builder *b, nir_def *value)
{
   nir_store_shared(b, value, nir_imm_int(b, 0), .align_mul = 16,
                    .write_mask = (1u << value->num_components) - 1u);
}

static void
check_uniform(nir_def *value)
{
   if (pectin_uniform_ssa(&wg_ops, value) != is_uniform_ssa(value, 0)) {
      fprintf(stderr, "uniform classification mismatch\n");
      exit(1);
   }
}

static nir_shader *
make_shader(enum scenario scenario, unsigned variant)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(&g_dev), "coarsen");
   b.shader->info.shared_size = 4096;
   b.shader->info.workgroup_size[0] = V3D_MAX_WG;
   b.shader->info.workgroup_size[1] = b.shader->info.workgroup_size[2] = 1;
   nir_def *wg = nir_load_workgroup_id(&b);
   nir_def *condition = nir_ieq_imm(&b, nir_channel(&b, wg, 0), 0);
   nir_def *uniform = nir_load_ubo(&b, 1, 32, nir_imm_int(&b, 0), nir_imm_int(&b, 0),
                                   .align_mul = 4, .range_base = 0, .range = 4);
   nir_def *tid = nir_load_local_invocation_index(&b);
   nir_def *value = nir_iadd(&b, tid, uniform);
   check_uniform(condition);
   check_uniform(value);
   for (unsigned i = 0; i < 19; ++i) {
      check_uniform(uniform);
      uniform = nir_iadd_imm(&b, uniform, 1);
   }
   switch (scenario) {
   case IDS: {
      nir_def *local = nir_load_local_invocation_id(&b);
      nir_def *global = nir_load_global_invocation_id(&b, variant & 1 ? 64 : 32);
      nir_def *shape = nir_load_workgroup_size(&b);
      nir_def *id = nir_load_subgroup_id(&b);
      nir_def *count = nir_load_num_subgroups(&b);
      save(&b, nir_load_num_workgroups(&b));
      emit_wg_shared_barrier(&b);
      save(&b, local);
      save(&b, global);
      save(&b, shape);
      save(&b, nir_iadd(&b, id, count));
      save(&b, uniform);
      break;
   }
   case PACKED_HALF: {
      nir_def *x = nir_u2u16(&b, value);
      nir_def *y = nir_u2u16(&b, tid);
      nir_def *v = variant & 1 ? nir_vec4(&b, x, y, y, x) : nir_vec2(&b, x, y);
      emit_wg_shared_barrier(&b);
      save(&b, v);
      break;
   }
   case MANY_VALUES: {
      nir_def *values[36];
      for (unsigned i = 0; i < ARRAY_SIZE(values); ++i)
         values[i] = nir_iadd_imm(&b, value, i + 1);
      emit_wg_shared_barrier(&b);
      for (unsigned i = 0; i < ARRAY_SIZE(values); ++i)
         save(&b, values[i]);
      break;
   }
   case PREFIX:
   case ESCAPE:
   case NESTED_PREFIX:
   case TWO_SIDED:
   case PHI: {
      nir_if *branch = nir_push_if(&b, condition);
      nir_def *x = nir_iadd_imm(&b, value, 3);
      if (scenario == NESTED_PREFIX) {
         nir_push_if(&b, nir_ine_imm(&b, tid, 0));
         save(&b, x);
         nir_pop_if(&b, NULL);
      } else {
         save(&b, x);
      }
      emit_wg_shared_barrier(&b);
      nir_def *then_def = nir_imul_imm(&b, scenario == ESCAPE ? x : value, 2);
      save(&b, then_def);
      nir_def *else_def = NULL;
      if (scenario == PHI || scenario == TWO_SIDED) {
         nir_push_else(&b, branch);
         else_def = nir_iadd_imm(&b, tid, 2);
         save(&b, else_def);
      }
      nir_pop_if(&b, branch);
      if (scenario == PHI)
         save(&b, nir_if_phi(&b, then_def, else_def));
      break;
   }
   case MANY_PHIS: {
      nir_def *left[18], *right[18], *merged[18];
      nir_if *branch = nir_push_if(&b, condition);
      emit_wg_shared_barrier(&b);
      for (unsigned i = 0; i < ARRAY_SIZE(left); ++i)
         left[i] = nir_iadd_imm(&b, value, i + 1);
      nir_push_else(&b, branch);
      for (unsigned i = 0; i < ARRAY_SIZE(right); ++i)
         right[i] = nir_iadd_imm(&b, tid, i + 2);
      nir_pop_if(&b, branch);
      for (unsigned i = 0; i < ARRAY_SIZE(merged); ++i)
         merged[i] = nir_if_phi(&b, left[i], right[i]);
      emit_wg_shared_barrier(&b);
      for (unsigned i = 0; i < ARRAY_SIZE(merged); ++i)
         save(&b, merged[i]);
      break;
   }
   case NESTED_BARRIER:
      nir_push_if(&b, nir_ieq_imm(&b, uniform, 1));
      save(&b, tid);
      nir_push_if(&b, condition);
      save(&b, value);
      emit_wg_shared_barrier(&b);
      save(&b, nir_iadd_imm(&b, value, 1));
      nir_pop_if(&b, NULL);
      nir_pop_if(&b, NULL);
      break;
   case INDIRECT_LOCAL: {
      /* A dynamically indexed function temporary can survive SSA lowering.
       * Both implementations must refuse the pass when that happens. */
      const struct glsl_type *array = glsl_array_type(glsl_uint_type(), 16, 0);
      nir_variable *temp = nir_local_variable_create(b.impl, array, "array");
      nir_store_array_var(&b, temp, nir_iand_imm(&b, tid, 15), value, 1);
      emit_wg_shared_barrier(&b);
      save(&b, nir_load_array_var(&b, temp, nir_iand_imm(&b, value, 15)));
      break;
   }
   case LOOP:
   case LOOP_PHI:
   case ORDINARY_LOOP: {
      nir_variable *iter = nir_local_variable_create(b.impl, glsl_uint_type(), "iteration");
      nir_store_var(&b, iter, nir_imm_int(&b, 0), 1);
      nir_loop *loop = nir_push_loop(&b);
      nir_def *step = nir_load_var(&b, iter);
      nir_push_if(&b, nir_uge_imm(&b, step, 3));
      nir_jump(&b, nir_jump_break);
      nir_pop_if(&b, NULL);
      nir_def *sum = nir_iadd(&b, value, step);
      if (scenario != ORDINARY_LOOP)
         emit_wg_shared_barrier(&b);
      save(&b, sum);
      nir_store_var(&b, iter, nir_iadd_imm(&b, step, 1), 1);
      nir_pop_loop(&b, loop);
      if (scenario == LOOP_PHI)
         save(&b, nir_load_var(&b, iter));
      break;
   }
   case IMAGEBLOCK: {
      nir_def *dst = nir_vec4(&b, value, tid, value, tid);
      nir_image_store(&b, nir_imm_int(&b, 0), dst, value, nir_imm_ivec4(&b, 0, 0, 0, 0), tid,
                      .image_dim = GLSL_SAMPLER_DIM_SUBPASS, .format = PIPE_FORMAT_R8G8B8A8_UNORM,
                      .src_type = nir_type_uint32, .access = ACCESS_COHERENT);
      break;
   }
   case SCOPE_NONE_ONLY:
      nir_barrier(&b, .execution_scope = SCOPE_NONE, .memory_scope = SCOPE_WORKGROUP,
                  .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
      break;
   default: abort();
   }
   save(&b, value);
   return b.shader;
}

#ifdef PECTIN_VARIANT_TEST
#include "variant_reference.inc"

_Static_assert(COUNT == 16 && IMAGEBLOCK == 11, "shared coarsening scenarios");
nir_shader *
pectin_variant_make(unsigned scenario, unsigned flags)
{
   return make_shader(scenario, flags);
}
#else
static size_t
compare(enum scenario scenario, unsigned variant, const uint32_t size[3])
{
   nir_shader *native = make_shader(scenario, variant);
   nir_shader *rust = nir_shader_clone(NULL, native);
   struct mfcs_pipeline a_pipeline = { .tmpl = native };
   struct mfcs_pipeline b_pipeline = { .tmpl = rust };
   reference_scan_template(&a_pipeline);
   scan_template(&b_pipeline);
   /* Compare every field, excluding trailing padding. */
   if (memcmp(&a_pipeline.usage, &b_pipeline.usage, offsetof(struct pectin_cs_usage, bar_if_phi) + 1)) {
      fprintf(stderr, "resource scan mismatch scenario=%u variant=%u\n", scenario, variant);
      exit(1);
   }
   if (reference_cs_has_uneven_loop(native) != cs_has_uneven_loop(rust)) {
      fprintf(stderr, "loop divergence mismatch scenario=%u variant=%u\n", scenario, variant);
      exit(1);
   }
   bool before = reference_coarsen_workgroup(native, size);
   bool after = coarsen_workgroup(rust, size);
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, native, false);
   nir_serialize(&b, rust, false);
   if (before != after || a.out_of_memory || b.out_of_memory || !a.size || a.size != b.size ||
       memcmp(a.data, b.data, a.size)) {
      fprintf(stderr, "coarsen mismatch scenario=%u variant=%u group=%ux%ux%u status=%d/%d bytes=%zu/%zu\n",
              scenario, variant, size[0], size[1], size[2], before, after, a.size, b.size);
      exit(1);
   }
   size_t bytes = a.size;
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(native);
   ralloc_free(rust);
   return bytes;
}

/* Distinguish a jump at the end of a barrier arm from a jump in an
 * inner branch. Check loop exits below an outer workgroup-uniform if. */
static void
check_control(unsigned flags)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(&g_dev), "loop exit");
   b.shader->info.shared_size = 16;
   b.shader->info.workgroup_size[0] = V3D_MAX_WG;
   b.shader->info.workgroup_size[1] = b.shader->info.workgroup_size[2] = 1;
   nir_def *group = nir_channel(&b, nir_load_workgroup_id(&b), 0);
   nir_def *tid = nir_load_local_invocation_index(&b);
   nir_push_if(&b, nir_ieq_imm(&b, group, 0));
   nir_variable *iter = nir_local_variable_create(b.impl, glsl_uint_type(), "iteration");
   nir_store_var(&b, iter, nir_imm_int(&b, 0), 1);
   nir_loop *loop = nir_push_loop(&b);
   nir_def *step = nir_load_var(&b, iter);
   nir_def *limit = flags & 1 ? tid : nir_imm_int(&b, 3);
   nir_push_if(&b, nir_uge(&b, step, limit));
   if (flags & 2)
      emit_wg_shared_barrier(&b);
   nir_jump(&b, nir_jump_break);
   nir_pop_if(&b, NULL);
   if (flags & 4)
      emit_wg_shared_barrier(&b);
   save(&b, tid);
   nir_store_var(&b, iter, nir_iadd_imm(&b, step, 1), 1);
   nir_pop_loop(&b, loop);
   nir_pop_if(&b, NULL);
   struct mfcs_pipeline original = {.tmpl = b.shader}, port = {.tmpl = b.shader};
   reference_scan_template(&original);
   scan_template(&port);
   const bool uneven = cs_has_uneven_loop(b.shader);
   if (original.usage.bar_in_loop != port.usage.bar_in_loop ||
       original.usage.bar_if_phi != port.usage.bar_if_phi ||
       port.usage.bar_in_loop != !!(flags & 6) || port.usage.bar_if_phi != !!(flags & 2) ||
       uneven != !!(flags & 1) || uneven != reference_cs_has_uneven_loop(b.shader)) {
      fprintf(stderr, "nested control mismatch flags=%u\n", flags);
      exit(1);
   }
   ralloc_free(b.shader);
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   for (unsigned flags = 0; flags < 8; flags++)
      check_control(flags);
   const uint32_t sizes[][3] = {
      {0, 1, 1}, {256, 1, 1}, {257, 1, 1}, {20, 20, 1}, {32, 16, 1},
      {17, 8, 4}, {16, 16, 3}, {19, 9, 5}, {32, 32, 1}, {1025, 1, 1},
   };
   size_t bytes = 0;
   unsigned count = 0;
   for (unsigned i = 0; i < ARRAY_SIZE(sizes); ++i) {
      for (unsigned s = 0; s < COUNT; ++s) {
         bytes += compare(s, i, sizes[i]);
         ++count;
      }
   }
   mf_device_finish(&g_dev);
   printf("Workgroup coarsening matched %u shaders (%zu bytes)\n", count, bytes);
   return 0;
}
#endif
