/* Only the generated Mesa packers and compile-time ABI checks live here.
 * Rust supplies resolved addresses and checks submission handles independently. */
#include "mfv3d.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "job_packets.h"
#include <stddef.h>
#include <stdlib.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(address) (*(address))
#define __gen_emit_reloc(data, address) ((void)0)
#define V3D_VERSION 71
#include "broadcom/cle/v3dx_pack.h"

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

LAYOUT(mf_compute_dispatch, 2128, 8);
FIELD(mf_compute_dispatch, wg_x, 8);
FIELD(mf_compute_dispatch, base_x, 20);
FIELD(mf_compute_dispatch, ubo_bo, 32);
FIELD(mf_compute_dispatch, ssbo_bo, 544);
FIELD(mf_compute_dispatch, ssbo_readonly_mask, 1568);
FIELD(mf_compute_dispatch, textures, 1576);
FIELD(mf_compute_dispatch, num_textures, 2088);
FIELD(mf_compute_dispatch, all_x, 2092);
FIELD(mf_compute_dispatch, not_first, 2104);
FIELD(mf_compute_dispatch, used, 2112);
FIELD(mf_compute_dispatch, used_count, 2120);
FIELD(mf_compute_dispatch, used_written, 2124);
LAYOUT(mf_texture_binding, 32, 8);
FIELD(mf_texture_binding, linear_filter, 8);
FIELD(mf_texture_binding, swizzle, 17);
FIELD(mf_texture_binding, min_lod, 22);
FIELD(mf_texture_binding, max_aniso, 26);
FIELD(mf_perf_counters, sync_bytes, 296);
FIELD(mf_perf_counters, sync_skipped_bytes, 304);
_Static_assert(MF_MAX_JOB_BOS == 64 && MF_CS_MAX_TEXTURES == 16 && QUNIFORM_UNIFORM == 1, "dispatch bounds");
_Static_assert(V3D_CSD_CFG012_WG_COUNT_SHIFT == 16 && V3D_CSD_CFG3_MAX_SG_ID_SHIFT == 20 &&
               V3D_CSD_CFG3_BATCHES_PER_SG_M1_SHIFT == 12 && V3D_CSD_CFG3_WGS_PER_SG_SHIFT == 8 &&
               V3D_CSD_CFG3_WG_SIZE_SHIFT == 0 && V3D_CSD_CFG5_SINGLE_SEG == 2 && V3D_CSD_CFG5_THREADING == 1,
               "CSD configuration");

LAYOUT(V3D71_TEXTURE_SHADER_STATE, 96, 4);
FIELD(V3D71_TEXTURE_SHADER_STATE, level_0_ub_pad, 24);
FIELD(V3D71_TEXTURE_SHADER_STATE, swizzle_a, 36);
FIELD(V3D71_TEXTURE_SHADER_STATE, texture_type, 56);
FIELD(V3D71_TEXTURE_SHADER_STATE, texture_base_pointer, 80);
FIELD(V3D71_TEXTURE_SHADER_STATE, transfer_func, 88);
LAYOUT(V3D71_SAMPLER_STATE, 64, 4);
FIELD(V3D71_SAMPLER_STATE, wrap_r, 28);
FIELD(V3D71_SAMPLER_STATE, min_level_of_detail, 48);
FIELD(V3D71_SAMPLER_STATE, anisotropy_enable, 60);

#define PACK(name, bytes) \
   _Static_assert(V3D71_##name##_length == bytes, #name); \
   void pectin_mesa_##name(uint8_t *out, const struct V3D71_##name *fields) \
   { V3D71_##name##_pack(NULL, out, fields); }
PACK(TEXTURE_SHADER_STATE, 24)
PACK(SAMPLER_STATE, 24)
