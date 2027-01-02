/* Check generated control flow and register-bound values before subsequent
 * V3D optimization. The Rust partial-group workload also executes the lowered NIR. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "barrier_reference.inc"
#include "coarsen_reference.inc"

bool
pectin_reference_coarsen(nir_shader *shader, const uint32_t size[3])
{
   return reference_coarsen_workgroup(shader, size);
}
