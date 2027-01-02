/* Check generated control flow and register-bound values before subsequent
 * V3D optimization. The Rust partial-group workload also executes the lowered NIR. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "barrier_reference.inc"
#include "coarsen_reference.inc"
#include "uneven_reference.inc"

/* Keep the independent reference routines in their original translation
 * unit while the Rust workloads own construction, dispatch and comparison. */
bool
pectin_reference_uniform(nir_def *value)
{
   return is_uniform_ssa(value, 0);
}

#ifdef PECTIN_VARIANT_TEST
#include "variant_reference.inc"
#else
struct pectin_cs_usage
pectin_reference_scan(nir_shader *shader)
{
   struct mfcs_pipeline pipeline = {.tmpl = shader};
   reference_scan_template(&pipeline);
   return pipeline.usage;
}

bool
pectin_reference_uneven(nir_shader *shader)
{
   return reference_cs_has_uneven_loop(shader);
}

bool
pectin_reference_coarsen(nir_shader *shader, const uint32_t size[3])
{
   return reference_coarsen_workgroup(shader, size);
}
#endif
