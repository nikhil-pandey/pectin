/* Native views for the independent V3D 7.1 decoder. Keep the generated
 * Mesa unpackers separate from the Rust driver's packet encoders. */
#include "mfv3d.h"
#include "clif_output.h"
#include "broadcom/cle/v3d_decoder.h"
#include "broadcom/clif/clif_dump.h"
#include "broadcom/qpu/qpu_instr.h"
#include "drm-uapi/v3d_drm.h"
#include <stddef.h>

#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(reloc) (*(reloc))
#define __gen_emit_reloc(cl, reloc)
#define __gen_unpack_address(cl, s, e) (__gen_unpack_uint(cl, s, e) << (31 - (e - s)))
#define V3D_VERSION 71
#include "broadcom/common/v3d_macros.h"
#include "broadcom/cle/v3dx_pack.h"

_Static_assert(sizeof(struct clif_output) == 40 && _Alignof(struct clif_output) == 8 &&
               offsetof(struct clif_output, log) == 0 && offsetof(struct clif_output, file) == 32, "CLIF stream");
_Static_assert(sizeof(struct v3d_field_iterator) == 304 && _Alignof(struct v3d_field_iterator) == 8 &&
               offsetof(struct v3d_field_iterator, name) == 8 && offsetof(struct v3d_field_iterator, value) == 136 &&
               sizeof(((struct v3d_field_iterator *)0)->name) == 128 &&
               sizeof(((struct v3d_field_iterator *)0)->value) == 128, "packet fields");

_Static_assert(sizeof(struct drm_v3d_submit_cl) == 72 && _Alignof(struct drm_v3d_submit_cl) == 8 &&
               offsetof(struct drm_v3d_submit_cl, bcl_start) == 0 && offsetof(struct drm_v3d_submit_cl, bcl_end) == 4 &&
               offsetof(struct drm_v3d_submit_cl, rcl_start) == 8 && offsetof(struct drm_v3d_submit_cl, rcl_end) == 12 &&
               offsetof(struct drm_v3d_submit_cl, qma) == 28 && offsetof(struct drm_v3d_submit_cl, qms) == 32 &&
               offsetof(struct drm_v3d_submit_cl, qts) == 36, "CLIF submission");

#define OPCODE(name, op) _Static_assert(V3D71_##name##_opcode == op, #name)
OPCODE(FLUSH, 4);
OPCODE(START_TILE_BINNING, 6);
OPCODE(END_OF_RENDERING, 13);
OPCODE(BRANCH_TO_SUB_LIST, 17);
OPCODE(RETURN_FROM_SUB_LIST, 18);
OPCODE(START_ADDRESS_OF_GENERIC_TILE_LIST, 20);
OPCODE(BRANCH_TO_IMPLICIT_TILE_LIST, 21);
OPCODE(SUPERTILE_COORDINATES, 23);
OPCODE(END_OF_LOADS, 26);
OPCODE(END_OF_TILE_MARKER, 27);
OPCODE(STORE_TILE_BUFFER_GENERAL, 29);
OPCODE(LOAD_TILE_BUFFER_GENERAL, 30);
OPCODE(INDEXED_PRIM_LIST, 32);
OPCODE(INDEXED_INSTANCED_PRIM_LIST, 34);
OPCODE(VERTEX_ARRAY_PRIMS, 36);
OPCODE(VERTEX_ARRAY_INSTANCED_PRIMS, 38);
OPCODE(GL_SHADER_STATE, 64);
OPCODE(GL_SHADER_STATE_INCLUDING_GS, 66);
OPCODE(DEPTH_BOUNDS_TEST_LIMITS, 93);
OPCODE(CFG_BITS, 96);
OPCODE(NUMBER_OF_LAYERS, 119);
OPCODE(TILE_BINNING_MODE_CFG, 120);
OPCODE(TILE_RENDERING_MODE_CFG_COMMON, 121);
OPCODE(MULTICORE_RENDERING_SUPERTILE_CFG, 122);
OPCODE(MULTICORE_RENDERING_TILE_LIST_SET_BASE, 123);
OPCODE(TILE_COORDINATES_IMPLICIT, 125);
OPCODE(TILE_LIST_INITIAL_BLOCK_SIZE, 126);
#undef OPCODE
_Static_assert(NONE == 8, "empty store");
_Static_assert(V3D71_GL_SHADER_STATE_RECORD_length == 32 && V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD_length == 16 &&
               V3D71_GEOMETRY_SHADER_STATE_RECORD_length == 16 && V3D71_TESSELLATION_GEOMETRY_COMMON_PARAMS_length == 4 &&
               V3D71_TESSELLATION_GEOMETRY_SHADER_PARAMS_length == 8 && V3D71_SAMPLER_STATE_length == 24 &&
               V3D71_TEXTURE_SHADER_STATE_length == 24 && V3D71_TILE_RENDERING_MODE_CFG_COMMON_length == 9,
               "packet lengths");
_Static_assert(TEXTURE_DATA_FORMAT_R8 == 0 && TEXTURE_DATA_FORMAT_R8UI == 97 && TEXTURE_DATA_FORMAT_RG8 == 2 &&
               TEXTURE_DATA_FORMAT_DEPTH_COMP16 == 21 && TEXTURE_DATA_FORMAT_RGBA16F == 18 &&
               TEXTURE_DATA_FORMAT_ASTC_4X4 == 64 && TEXTURE_DATA_FORMAT_ASTC_12X12 == 77 &&
               MF_FORMAT_ASTC_12X12 - MF_FORMAT_ASTC_4X4 == 13, "texture types");
_Static_assert(V3D_QPU_WADDR_TMUA == 12 && V3D_QPU_WADDR_TMUAU == 13 && V3D_QPU_WADDR_TMUS == 33 &&
               V3D_QPU_WADDR_TMUSCM == 40 && V3D_QPU_WADDR_TMUSF == 41 && V3D_QPU_WADDR_TMUSLOD == 42,
               "TMU writes");

_Static_assert(V3D71_TILE_COORDINATES_IMPLICIT_opcode == 125 && V3D71_TILE_COORDINATES_IMPLICIT_length == 1 &&
               V3D71_END_OF_LOADS_opcode == 26 && V3D71_END_OF_LOADS_length == 1 &&
               V3D71_END_OF_TILE_MARKER_opcode == 27 && V3D71_CLEAR_RENDER_TARGETS_opcode == 25 &&
               V3D71_LOAD_TILE_BUFFER_GENERAL_opcode == 30 && V3D71_LOAD_TILE_BUFFER_GENERAL_length == 13 &&
               V3D71_STORE_TILE_BUFFER_GENERAL_opcode == 29 && V3D71_STORE_TILE_BUFFER_GENERAL_length == 13,
               "V3D 7.1 tile list opcodes and sizes");
_Static_assert(Z == 9 && STENCIL == 10 && V3D_OUTPUT_IMAGE_FORMAT_D32F == 40 &&
               V3D_OUTPUT_IMAGE_FORMAT_D16 == 42 && V3D_OUTPUT_IMAGE_FORMAT_S8 == 44 &&
               V3D_MEMORY_FORMAT_RASTER == 0 && V3D_MEMORY_FORMAT_UIF_NO_XOR == 4 &&
               V3D_MEMORY_FORMAT_UIF_XOR == 5 && V3D_DECIMATE_MODE_SAMPLE_0 == 0 &&
               V3D_DECIMATE_MODE_ALL_SAMPLES == 3, "V3D 7.1 depth and stencil fields");

/* The decoder calls the generated unpackers directly. Check each
 * selected field in their native output, including the two byte flags. */
#define UNPACK(alias, packet) \
   _Static_assert(sizeof(struct V3D71_##packet) <= 96 && _Alignof(struct V3D71_##packet) == 4, #packet); \
   __typeof__(&V3D71_##packet##_unpack) const pectin_unpack_##alias = V3D71_##packet##_unpack
#define FIELD(packet, field, offset, bytes) \
   _Static_assert(offsetof(struct V3D71_##packet, field) == offset && \
                  sizeof(((struct V3D71_##packet *)0)->field) == bytes, #packet "." #field)

UNPACK(shader, GL_SHADER_STATE);
FIELD(GL_SHADER_STATE, address, 4, 4);
FIELD(GL_SHADER_STATE, number_of_attribute_arrays, 8, 4);
UNPACK(shader_gs, GL_SHADER_STATE_INCLUDING_GS);
FIELD(GL_SHADER_STATE_INCLUDING_GS, address, 4, 4);
FIELD(GL_SHADER_STATE_INCLUDING_GS, number_of_attribute_arrays, 8, 4);
UNPACK(tiles, START_ADDRESS_OF_GENERIC_TILE_LIST);
FIELD(START_ADDRESS_OF_GENERIC_TILE_LIST, start, 4, 4);
FIELD(START_ADDRESS_OF_GENERIC_TILE_LIST, end, 8, 4);
UNPACK(config, CFG_BITS);
FIELD(CFG_BITS, depth_bounds_test_enable, 28, 1);
UNPACK(depth, DEPTH_BOUNDS_TEST_LIMITS);
FIELD(DEPTH_BOUNDS_TEST_LIMITS, lower_test_limit, 4, 4);
FIELD(DEPTH_BOUNDS_TEST_LIMITS, upper_test_limit, 8, 4);
UNPACK(branch, BRANCH_TO_SUB_LIST);
FIELD(BRANCH_TO_SUB_LIST, address, 4, 4);
UNPACK(layers, NUMBER_OF_LAYERS);
FIELD(NUMBER_OF_LAYERS, number_of_layers, 4, 4);
UNPACK(binning, TILE_BINNING_MODE_CFG);
FIELD(TILE_BINNING_MODE_CFG, height_in_pixels, 4, 4);
FIELD(TILE_BINNING_MODE_CFG, width_in_pixels, 8, 4);
FIELD(TILE_BINNING_MODE_CFG, log2_tile_height, 12, 4);
FIELD(TILE_BINNING_MODE_CFG, log2_tile_width, 16, 4);
UNPACK(rendering, TILE_RENDERING_MODE_CFG_COMMON);
FIELD(TILE_RENDERING_MODE_CFG_COMMON, log2_tile_height, 8, 4);
FIELD(TILE_RENDERING_MODE_CFG_COMMON, log2_tile_width, 12, 4);
FIELD(TILE_RENDERING_MODE_CFG_COMMON, image_height_pixels, 36, 4);
FIELD(TILE_RENDERING_MODE_CFG_COMMON, image_width_pixels, 40, 4);
UNPACK(supertile, MULTICORE_RENDERING_SUPERTILE_CFG);
FIELD(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_height_in_supertiles, 20, 4);
FIELD(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_width_in_supertiles, 24, 4);
UNPACK(load, LOAD_TILE_BUFFER_GENERAL);
FIELD(LOAD_TILE_BUFFER_GENERAL, address, 4, 4);
FIELD(LOAD_TILE_BUFFER_GENERAL, height_in_ub_or_stride, 12, 4);
FIELD(LOAD_TILE_BUFFER_GENERAL, input_image_format, 20, 4);
FIELD(LOAD_TILE_BUFFER_GENERAL, decimate_mode, 24, 4);
FIELD(LOAD_TILE_BUFFER_GENERAL, memory_format, 32, 4);
FIELD(LOAD_TILE_BUFFER_GENERAL, buffer_to_load, 36, 4);
UNPACK(store, STORE_TILE_BUFFER_GENERAL);
FIELD(STORE_TILE_BUFFER_GENERAL, address, 4, 4);
FIELD(STORE_TILE_BUFFER_GENERAL, height_in_ub_or_stride, 12, 4);
FIELD(STORE_TILE_BUFFER_GENERAL, output_image_format, 20, 4);
FIELD(STORE_TILE_BUFFER_GENERAL, decimate_mode, 24, 4);
FIELD(STORE_TILE_BUFFER_GENERAL, memory_format, 36, 4);
FIELD(STORE_TILE_BUFFER_GENERAL, buffer_to_store, 40, 4);
UNPACK(stages, GL_SHADER_STATE_RECORD);
FIELD(GL_SHADER_STATE_RECORD, fragment_shader_code_address, 56, 4);
FIELD(GL_SHADER_STATE_RECORD, fragment_shader_uniforms_address, 64, 4);
FIELD(GL_SHADER_STATE_RECORD, vertex_shader_code_address, 68, 4);
FIELD(GL_SHADER_STATE_RECORD, vertex_shader_uniforms_address, 76, 4);
FIELD(GL_SHADER_STATE_RECORD, coordinate_shader_code_address, 80, 4);
FIELD(GL_SHADER_STATE_RECORD, coordinate_shader_uniforms_address, 88, 4);
UNPACK(attribute, GL_SHADER_STATE_ATTRIBUTE_RECORD);
FIELD(GL_SHADER_STATE_ATTRIBUTE_RECORD, address, 0, 4);
UNPACK(geometry, GEOMETRY_SHADER_STATE_RECORD);
FIELD(GEOMETRY_SHADER_STATE_RECORD, geometry_bin_mode_shader_code_address, 0, 4);
FIELD(GEOMETRY_SHADER_STATE_RECORD, geometry_bin_mode_shader_uniforms_address, 8, 4);
FIELD(GEOMETRY_SHADER_STATE_RECORD, geometry_render_mode_shader_code_address, 12, 4);
FIELD(GEOMETRY_SHADER_STATE_RECORD, geometry_render_mode_shader_uniforms_address, 20, 4);
UNPACK(common, TESSELLATION_GEOMETRY_COMMON_PARAMS);
FIELD(TESSELLATION_GEOMETRY_COMMON_PARAMS, geometry_shader_output_format, 20, 4);
FIELD(TESSELLATION_GEOMETRY_COMMON_PARAMS, geometry_shader_instances, 24, 4);
UNPACK(params, TESSELLATION_GEOMETRY_SHADER_PARAMS);
FIELD(TESSELLATION_GEOMETRY_SHADER_PARAMS, gs_output_segment_size_in_sectors, 24, 4);
UNPACK(sampler, SAMPLER_STATE);
FIELD(SAMPLER_STATE, maximum_anisotropy, 16, 4);
FIELD(SAMPLER_STATE, max_level_of_detail, 44, 4);
FIELD(SAMPLER_STATE, min_level_of_detail, 48, 4);
FIELD(SAMPLER_STATE, anisotropy_enable, 60, 1);
UNPACK(texture, TEXTURE_SHADER_STATE);
FIELD(TEXTURE_SHADER_STATE, texture_type, 56, 4);
FIELD(TEXTURE_SHADER_STATE, image_height, 64, 4);
FIELD(TEXTURE_SHADER_STATE, image_width, 68, 4);
FIELD(TEXTURE_SHADER_STATE, texture_base_pointer, 80, 4);
#undef FIELD
#undef UNPACK
