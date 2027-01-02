#pragma once

// Included by fixed_draw.h after the generated program and renderer types.
#include <broadcom/common/v3d_csd.h>

_Static_assert(V3D_CSD_CFG012_WG_COUNT_SHIFT == 16 && V3D_CSD_CFG3_OVERLAP_WITH_PREV == (1u << 26) &&
               V3D_CSD_CFG3_MAX_SG_ID_SHIFT == 20 && V3D_CSD_CFG3_BATCHES_PER_SG_M1_SHIFT == 12 &&
               V3D_CSD_CFG3_WGS_PER_SG_SHIFT == 8 && V3D_CSD_CFG3_WG_SIZE_SHIFT == 0 &&
               V3D_CSD_CFG5_THREADING == 1 && V3D_CSD_CFG5_SINGLE_SEG == 2, "Fixed dispatch fields");
_Static_assert(sizeof(PectinCsdJob) == 32 && _Alignof(PectinCsdJob) == 4 &&
               offsetof(PectinCsdJob, cfg) == 0 && offsetof(PectinCsdJob, cfg7) == 28, "Fixed compute job");
_Static_assert(PECTIN_CREATE_BUFFER == 2 && PECTIN_RELEASE_BUFFER == 3 && PECTIN_SUBMIT_CSD == 6 &&
               PECTIN_SYNC_BUFFER == 7 && PECTIN_IMPORT_SURFACE == 8 && kIOMapAnywhere == 1,
               "Fixed renderer user client");

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(Pectin##type) == bytes && _Alignof(Pectin##type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(Pectin##type, field) == offset, #type "." #field)

LAYOUT(GpuBuffer, 24, 8);
FIELD(GpuBuffer, handle, 0);
FIELD(GpuBuffer, gpuVa, 4);
FIELD(GpuBuffer, size, 8);
FIELD(GpuBuffer, cpu, 16);
LAYOUT(CommandStream, 24, 8);
FIELD(CommandStream, base, 0);
FIELD(CommandStream, cur, 8);
FIELD(CommandStream, gpuBase, 16);
FIELD(CommandStream, cap, 20);
LAYOUT(RenderPass, 224, 8);
FIELD(RenderPass, target, 0);
FIELD(RenderPass, binning, 40);
FIELD(RenderPass, rendering, 64);
FIELD(RenderPass, indirect_bytes, 88);
FIELD(RenderPass, vertex_bytes, 92);
FIELD(RenderPass, dependencies, 96);
FIELD(RenderPass, dependency_count, 208);
FIELD(RenderPass, draws, 212);
FIELD(RenderPass, active, 216);
LAYOUT(Renderer, 432, 8);
FIELD(Renderer, conn, 0);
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
FIELD(Renderer, stats.passes, 400);
FIELD(Renderer, stats.draws, 408);
FIELD(Renderer, stats.dispatches, 416);
FIELD(Renderer, stats.microseconds, 424);
LAYOUT(Bindings, 24, 8);
FIELD(Bindings, storage, 8);
LAYOUT(GpuInfo, 136, 8);
FIELD(GpuInfo, ver, 28);
FIELD(GpuInfo, iprev, 32);
FIELD(GpuInfo, fb_blits, 104);
LAYOUT(Upload, 4, 2);
FIELD(Upload, count, 2);
LAYOUT(Program, 22, 2);
FIELD(Program, byte_offset, 0);
FIELD(Program, first_uniform, 2);
FIELD(Program, uniform_count, 4);
FIELD(Program, threads, 6);
FIELD(Program, single_seg, 7);
FIELD(Program, vpm_in, 8);
FIELD(Program, vpm_out, 9);
FIELD(Program, As, 10);
FIELD(Program, Ve, 11);
FIELD(Program, num_inputs, 12);
FIELD(Program, writes_z, 13);
FIELD(Program, disable_ez, 14);
FIELD(Program, uses_center_w, 15);
FIELD(Program, lock_sb, 16);
FIELD(Program, impl_pl, 17);
FIELD(Program, vattr_sizes, 18);
LAYOUT(Pipeline, 66, 2);
FIELD(Pipeline, coordinate, 0);
FIELD(Pipeline, vertex, 22);
FIELD(Pipeline, fragment, 44);
LAYOUT(Draw, 80, 8);
FIELD(Draw, pipe, 0);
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
#undef FIELD
#undef LAYOUT

// Bind these records in the translation unit that owns the generated table.
_Static_assert(sizeof(pectin_uploads) / sizeof(*pectin_uploads) == 29, "resident programs");
const PectinUpload *const pectin_fixed_uploads = pectin_uploads;
const uint64_t *const pectin_fixed_code = pectin_code;
const size_t pectin_fixed_code_bytes = sizeof(pectin_code);
const PectinProgram *const pectin_fixed_saxpy = &pectin_cs_saxpy_f32;
const PectinProgram *const pectin_fixed_fill = &pectin_cs_fill_u32;
const PectinUniform *const pectin_fixed_uniforms = pectin_bindings;
const size_t pectin_fixed_entries = sizeof(pectin_bindings) / sizeof(*pectin_bindings);

bool pectin_initialize(PectinRenderer *, mach_port_t, const PectinGpuInfo *);
bool pectin_import(mach_port_t, uint32_t, uint32_t *, uint32_t *);
bool pectin_compute(PectinRenderer *, bool, PectinBindings, uint32_t, const uint32_t *, uint64_t *);
