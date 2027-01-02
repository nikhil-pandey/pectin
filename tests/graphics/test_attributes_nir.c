/* Compare render system values and output metadata before V3D optimization. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "attributes_reference.inc"

static size_t bytes;
static unsigned cases;

static void
compare(nir_shader *original, nir_shader *port, unsigned variant, unsigned step)
{
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, original, false);
   nir_serialize(&b, port, false);
   if (a.out_of_memory || b.out_of_memory || !a.size || a.size != b.size || memcmp(a.data, b.data, a.size) ||
       original->info.outputs_written != port->info.outputs_written ||
       (original->info.stage == MESA_SHADER_FRAGMENT && original->info.fs.uses_discard != port->info.fs.uses_discard)) {
      fprintf(stderr, "render attribute mismatch stage=%u variant=%u step=%u bytes=%zu/%zu\n",
              original->info.stage, variant, step, a.size, b.size);
      exit(1);
   }
   ++cases;
   bytes += a.size;
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(original);
   ralloc_free(port);
}

static void
output(nir_builder *b, unsigned location, const struct glsl_type *type, nir_def *value)
{
   nir_variable *var = nir_variable_create(b->shader, nir_var_shader_out, type, "out");
   var->data.location = location;
   b->shader->info.outputs_written |= BITFIELD64_BIT(location);
   nir_store_var(b, var, value, (1u << value->num_components) - 1);
}

static void
vertex(unsigned variant, unsigned sample, float size)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(&g_dev), "attributes");
   nir_def *id = nir_load_vertex_id(&b);
   if (variant & 1) {
      id = nir_iadd(&b, id, nir_load_base_vertex(&b));
      id = nir_isub(&b, id, nir_load_base_vertex(&b));
   }
   output(&b, VARYING_SLOT_VAR0, glsl_int_type(), id);
   /* Absent, float4, float3 or half4 position. */
   const unsigned pos = (variant >> 1) & 3;
   if (pos) {
      const unsigned channels = pos == 2 ? 3 : 4;
      const enum glsl_base_type type = pos == 3 ? GLSL_TYPE_FLOAT16 : GLSL_TYPE_FLOAT;
      nir_def *p = nir_imm_vec4(&b, 0.1f, 0.2f, 0.5f, 1.0f);
      p = nir_trim_vector(&b, p, channels);
      output(&b, VARYING_SLOT_POS, glsl_vector_type(type, channels), pos == 3 ? nir_f2f16(&b, p) : p);
   }
   /* Absent, float, half or non-scalar size. */
   const unsigned ps = variant >> 3;
   if (ps) {
      const unsigned channels = ps == 3 ? 2 : 1;
      const enum glsl_base_type type = ps == 2 ? GLSL_TYPE_FLOAT16 : GLSL_TYPE_FLOAT;
      nir_def *value = nir_imm_float(&b, size);
      if (ps == 2)
         value = nir_f2f16(&b, value);
      if (ps == 3)
         value = nir_vec2(&b, value, value);
      output(&b, VARYING_SLOT_PSIZ, glsl_vector_type(type, channels), value);
   }
   nir_shader *original = b.shader;
   nir_shader *port = nir_shader_clone(NULL, original);
   NIR_PASS(_, original, nir_shader_intrinsics_pass, reference_rp_lower_base_vertex, nir_metadata_control_flow, NULL);
   NIR_PASS(_, port, nir_shader_intrinsics_pass, rp_lower_base_vertex, nir_metadata_control_flow, NULL);
   reference_rp_lower_point_size(original);
   struct rp_compile_job job = { .vs = port };
   pectin_test_attributes(&rp_attribute_ops, &job, false, 0);
   compare(original, port, variant, sample);
}

static void
fragment(unsigned variant, unsigned step)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "attributes");
   /* Absent, point coordinate, unrelated varying, wrong width or half2. */
   const unsigned coord = variant >> 3;
   nir_def *color = nir_imm_vec4(&b, 0, 0, 0, 1);
   if (coord) {
      const unsigned channels = coord == 3 ? 3 : 2;
      const enum glsl_base_type type = coord == 4 ? GLSL_TYPE_FLOAT16 : GLSL_TYPE_FLOAT;
      nir_variable *input = nir_variable_create(b.shader, nir_var_shader_in, glsl_vector_type(type, channels), "input");
      input->data.location = coord == 2 ? VARYING_SLOT_VAR0 : VARYING_SLOT_PNTC;
      nir_def *value = nir_fadd(&b, nir_load_var(&b, input), nir_load_var(&b, input));
      if (coord == 4)
         value = nir_f2f32(&b, value);
      color = nir_vec4(&b, nir_channel(&b, value, 0), nir_channel(&b, value, 1),
                        nir_imm_float(&b, 0), nir_imm_float(&b, 1));
   }
   output(&b, FRAG_RESULT_DATA0, glsl_vec_type(4), color);
   if (variant & 1)
      output(&b, FRAG_RESULT_STENCIL, glsl_int_type(), nir_imm_int(&b, 0xa5));
   if (variant & 2)
      output(&b, FRAG_RESULT_SAMPLE_MASK, glsl_int_type(), nir_imm_int(&b, 3));
   if (variant & 4)
      output(&b, FRAG_RESULT_DEPTH, glsl_float_type(), nir_imm_float(&b, 0.25f));
   nir_shader *original = b.shader;
   nir_shader *port = nir_shader_clone(NULL, original);
   reference_rp_lower_stencil(original, step);
   struct rp_compile_job job = { .fs = port };
   pectin_test_attributes(&rp_attribute_ops, &job, true, step);
   NIR_PASS(_, original, nir_shader_intrinsics_pass, reference_rp_flip_point_coord, nir_metadata_control_flow, NULL);
   NIR_PASS(_, port, nir_shader_intrinsics_pass, rp_flip_point_coord, nir_metadata_control_flow, NULL);
   compare(original, port, variant, step);
}

enum { XR_RGB, XR_RGBA, XR_REPEAT, XR_RG, XR_HALF, XR_UINT, XR_PARTIAL, XR_OTHER, XR_VARIANTS };

static void
xr_fragment(unsigned variant, unsigned mask)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "BGR10_XR");
   /* Match AIR framebuffer fetch, including the alpha load for RGB outputs. */
   nir_def *channels[4];
   for (unsigned i = 0; i < 4; i++)
      channels[i] = nir_load_tlb_color_brcm(&b, 1, 32, nir_imm_int(&b, variant == XR_OTHER),
                                            .base = 0, .component = i);
   const unsigned count = variant == XR_RGB ? 3 : variant == XR_RG ? 2 : 4;
   nir_def *color = nir_vec(&b, channels, count);
   enum glsl_base_type type = GLSL_TYPE_FLOAT;
   if (variant == XR_HALF) {
      type = GLSL_TYPE_FLOAT16;
      color = nir_f2f16(&b, color);
   } else if (variant == XR_UINT) {
      type = GLSL_TYPE_UINT;
      color = nir_f2u32(&b, color);
   }
   nir_variable *out = nir_variable_create(b.shader, nir_var_shader_out, glsl_vector_type(type, count), "out");
   out->data.location = variant == XR_OTHER ? FRAG_RESULT_DATA1 : FRAG_RESULT_DATA0;
   b.shader->info.outputs_written |= BITFIELD64_BIT(out->data.location);
   nir_store_var(&b, out, color, variant == XR_PARTIAL ? 5 : (1u << count) - 1);
   if (variant == XR_REPEAT)
      nir_store_var(&b, out, nir_imm_vec4(&b, -1.0f, 0.5f, 1.5f, 0.0f), 15);

   nir_shader *original = b.shader;
   nir_shader *port = nir_shader_clone(NULL, original);
   struct rp_xr_lower ref = { .mask = mask }, rust = { .mask = mask };
   NIR_PASS(_, original, nir_shader_intrinsics_pass, reference_rp_xr_instr, nir_metadata_control_flow, &ref);
   NIR_PASS(_, port, nir_shader_intrinsics_pass, rp_xr_instr, nir_metadata_control_flow, &rust);
   if (ref.invalid != rust.invalid || !!ref.packed != !!rust.packed) {
      fprintf(stderr, "XR output state mismatch variant=%u mask=%u\n", variant, mask);
      exit(1);
   }
   compare(original, port, variant, mask);
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const float sizes[] = { -1.0f, -0.0f, 0.03f, 0.0625f, 0.5f, 1.0f, 511.0f, 1000.0f, INFINITY, NAN };
   for (unsigned variant = 0; variant < 32; variant++)
      for (unsigned i = 0; i < ARRAY_SIZE(sizes); i++)
         vertex(variant, i, sizes[i]);
   for (unsigned variant = 0; variant < 40; variant++)
      for (unsigned step = 0; step <= 8; step++)
         fragment(variant, step);
   for (unsigned variant = 0; variant < XR_VARIANTS; variant++)
      for (unsigned mask = 0; mask < 16; mask++)
         xr_fragment(variant, mask);
   mf_device_finish(&g_dev);
   printf("Render attributes matched %u shaders (%zu bytes)\n", cases, bytes);
   return 0;
}
