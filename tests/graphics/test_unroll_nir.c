/* Compare the complete optimization sequence, including restored compiler options. */
#define PECTIN_AIR_POINTER_TEST
#include "air_lower.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_serialize.h"
#include "nir_options.h"
#include "unroll_reference.inc"

static void
body(nir_builder *b, nir_variable *array, unsigned depth, unsigned flags, unsigned limit, nir_def *i)
{
   if (depth) {
      nir_variable *iter = nir_local_variable_create(b->impl, glsl_uint_type(), "iteration");
      nir_store_var(b, iter, nir_imm_int(b, 0), 1);
      nir_loop *loop = nir_push_loop(b);
      nir_def *step = nir_load_var(b, iter);
      nir_push_if(b, nir_uge_imm(b, step, limit));
      nir_jump(b, nir_jump_break);
      nir_pop_if(b, NULL);
      body(b, array, depth - 1, flags, limit, step);
      nir_store_var(b, iter, nir_iadd_imm(b, step, 1), 1);
      nir_pop_loop(b, loop);
      return;
   }
   nir_def *zero = nir_imm_int(b, 0);
   nir_def *tid = nir_load_local_invocation_index(b);
   if (flags & 1) {
      nir_push_if(b, nir_ieq_imm(b, tid, 0));
      if (flags & 2)
         nir_push_else(b, NULL);
   }
   nir_def *index = flags & 4 ? zero : nir_iand_imm(b, i, 7);
   nir_store_array_var(b, array, index, tid, 1);
   nir_def *value = nir_load_array_var(b, array, flags & 8 ? zero : index);
   nir_store_ssbo(b, value, zero, zero, .align_mul = 4);
   if (flags & 1)
      nir_pop_if(b, NULL);
}

int
main(void)
{
   glsl_type_singleton_init_or_ref();
   unsigned cases = 0;
   size_t bytes = 0;
   const unsigned bounds[] = {1, 3, 8, 64, 65};
   for (unsigned depth = 0; depth < 3; ++depth)
      for (unsigned flags = 0; flags < 16; ++flags)
         for (unsigned k = 0; k < ARRAY_SIZE(bounds); ++k) {
            if (!(flags & 1) && (flags & 2)) continue;
            nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &pectin_v3d71_options, "unroll");
            b.shader->info.workgroup_size[0] = 8;
            b.shader->info.workgroup_size[1] = b.shader->info.workgroup_size[2] = 1;
            const struct glsl_type *type = glsl_array_type(glsl_uint_type(), 8, 0);
            nir_variable *array = nir_local_variable_create(b.impl, type, "private");
            body(&b, array, depth, flags, bounds[k], nir_load_local_invocation_index(&b));
            nir_shader *port = nir_shader_clone(NULL, b.shader);
            nir_validate_shader(b.shader, "before private array unrolling");
            unroll_private_array_loops(b.shader);
            mf_air_unroll(port);
            nir_validate_shader(port, "after private array unrolling");
            struct blob original, rust;
            blob_init(&original);
            blob_init(&rust);
            nir_serialize(&original, b.shader, false);
            nir_serialize(&rust, port, false);
            if (port->options != &pectin_v3d71_options || original.out_of_memory || rust.out_of_memory ||
                !original.size || original.size != rust.size || memcmp(original.data, rust.data, original.size)) {
               fprintf(stderr, "loop mismatch depth=%u flags=%u bound=%u\n", depth, flags, bounds[k]);
               return 1;
            }
            ++cases;
            bytes += original.size;
            blob_finish(&original);
            blob_finish(&rust);
            ralloc_free(port);
            ralloc_free(b.shader);
         }
   glsl_type_singleton_decref();
   printf("Matched %u private array shaders (%zu bytes)\n", cases, bytes);
   return 0;
}
