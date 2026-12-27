/* Use the pinned Mesa device probe, including optional parameter requests.
 * Only the compiler, GLSL singleton and shader cache lifetimes are scripted. */
#include "device_mesa.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "compiler/glsl_types.h"
#include "common/v3d_device_info.c"

#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#include "common/job_sizing.h"

struct compiler_state compiler_state;
struct v3d_compiler { unsigned id; };
static const struct v3d_compiler compiler = { 1 };

void glsl_type_singleton_init_or_ref(void)
{
   ++compiler_state.refs;
}

void glsl_type_singleton_decref(void)
{
   assert(compiler_state.refs);
   --compiler_state.refs;
}

const struct v3d_compiler *v3d_compiler_init(const struct v3d_device_info *info, uint32_t inline_buffers)
{
   assert(compiler_state.refs && info && info->ver == 71 && !inline_buffers);
   ++compiler_state.inits;
   compiler_state.info = info;
   return compiler_state.reject ? NULL : &compiler;
}

void v3d_compiler_free(const struct v3d_compiler *value)
{
   assert(compiler_state.refs && compiler_state.cache_frees && value == &compiler);
   ++compiler_state.frees;
}

void mf_shader_cache_free(struct mf_device *dev)
{
   assert(dev->devinfo == compiler_state.info && !compiler_state.frees);
   ++compiler_state.cache_frees;
}
