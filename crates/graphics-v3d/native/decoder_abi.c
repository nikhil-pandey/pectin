/* Native views for the independent V3D 7.1 decoder. Keep the generated
 * Mesa unpackers separate from the Rust driver's packet encoders. */
#include "mfv3d.h"
#include "clif_output.h"
#include "broadcom/cle/v3d_decoder.h"
#include "broadcom/clif/clif_dump.h"
#include "broadcom/qpu/qpu_instr.h"
#include "drm-uapi/v3d_drm.h"
#include "broadcom/common/v3d_tiling.h"
#include "util/box.h"
#include <stddef.h>
#include <string.h>

#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(reloc) (*(reloc))
#define __gen_emit_reloc(cl, reloc)
#define __gen_unpack_address(cl, s, e) (__gen_unpack_uint(cl, s, e) << (31 - (e - s)))
#define V3D_VERSION 71
#include "broadcom/common/v3d_macros.h"
#include "broadcom/cle/v3dx_pack.h"

/* The diagnostic and command-list workload share the same image transfers. */
_Static_assert(sizeof(enum v3d_tiling_mode) == 4 && V3D_TILING_UIF_NO_XOR == 4 &&
               V3D_TILING_UIF_XOR == 5, "Mesa tiling modes");
_Static_assert(sizeof(struct pipe_box) == 20 && _Alignof(struct pipe_box) == 4 &&
               offsetof(struct pipe_box, x) == 0 && offsetof(struct pipe_box, width) == 4 &&
               offsetof(struct pipe_box, y) == 8 && offsetof(struct pipe_box, height) == 12 &&
               offsetof(struct pipe_box, z) == 16 && offsetof(struct pipe_box, depth) == 18, "Mesa region");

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

/* Project the active union arm and its bitfields without interpreting the instruction. */
bool
pectin_decoder_instruction(const struct v3d_device_info *dev, uint64_t word, uint8_t fields[9])
{
   struct v3d_qpu_instr instr;
   if (!v3d_qpu_instr_unpack(dev, word, &instr))
      return false;
   if (instr.type == V3D_QPU_INSTR_TYPE_ALU) {
      fields[0] = instr.sig.thrsw;
      fields[1] = instr.sig.ldunif;
      fields[2] = instr.sig.ldunifrf;
      fields[3] = instr.sig.wrtmuc;
      fields[4] = instr.alu.add.magic_write;
      fields[5] = instr.alu.add.waddr;
      fields[6] = instr.alu.mul.magic_write;
      fields[7] = instr.alu.mul.waddr;
   } else {
      fields[8] = instr.branch.ub;
   }
   return true;
}

#define UNPACK(type, v) struct V3D71_##type v; V3D71_##type##_unpack(p, &v)

/* Use Mesa's generated records and preserve every float bit in the return words. */
void
pectin_decoder_packet(const uint8_t *p, uint8_t opcode, uint32_t words[4])
{
   switch (opcode) {
   case V3D71_GL_SHADER_STATE_opcode: {
      UNPACK(GL_SHADER_STATE, v);
      words[0] = v.address;
      words[1] = v.number_of_attribute_arrays;
      break;
   }
   case V3D71_GL_SHADER_STATE_INCLUDING_GS_opcode: {
      UNPACK(GL_SHADER_STATE_INCLUDING_GS, v);
      words[0] = v.address;
      words[1] = v.number_of_attribute_arrays;
      break;
   }
   case V3D71_START_ADDRESS_OF_GENERIC_TILE_LIST_opcode: {
      UNPACK(START_ADDRESS_OF_GENERIC_TILE_LIST, v);
      words[0] = v.start;
      words[1] = v.end;
      break;
   }
   case V3D71_CFG_BITS_opcode: {
      UNPACK(CFG_BITS, v);
      words[0] = v.depth_bounds_test_enable;
      break;
   }
   case V3D71_DEPTH_BOUNDS_TEST_LIMITS_opcode: {
      UNPACK(DEPTH_BOUNDS_TEST_LIMITS, v);
      memcpy(&words[0], &v.lower_test_limit, 4);
      memcpy(&words[1], &v.upper_test_limit, 4);
      break;
   }
   case V3D71_BRANCH_TO_SUB_LIST_opcode: {
      UNPACK(BRANCH_TO_SUB_LIST, v);
      words[0] = v.address;
      break;
   }
   case V3D71_NUMBER_OF_LAYERS_opcode: {
      UNPACK(NUMBER_OF_LAYERS, v);
      words[0] = v.number_of_layers;
      break;
   }
   case V3D71_TILE_BINNING_MODE_CFG_opcode: {
      UNPACK(TILE_BINNING_MODE_CFG, v);
      words[0] = v.width_in_pixels;
      words[1] = v.height_in_pixels;
      words[2] = v.log2_tile_width;
      words[3] = v.log2_tile_height;
      break;
   }
   case V3D71_TILE_RENDERING_MODE_CFG_COMMON_opcode: {
      UNPACK(TILE_RENDERING_MODE_CFG_COMMON, v);
      words[0] = v.image_width_pixels;
      words[1] = v.image_height_pixels;
      words[2] = v.log2_tile_width;
      words[3] = v.log2_tile_height;
      break;
   }
   case V3D71_MULTICORE_RENDERING_SUPERTILE_CFG_opcode: {
      UNPACK(MULTICORE_RENDERING_SUPERTILE_CFG, v);
      words[0] = v.total_frame_width_in_supertiles;
      words[1] = v.total_frame_height_in_supertiles;
      break;
   }
   case V3D71_LOAD_TILE_BUFFER_GENERAL_opcode: {
      UNPACK(LOAD_TILE_BUFFER_GENERAL, v);
      words[0] = v.address;
      break;
   }
   case V3D71_STORE_TILE_BUFFER_GENERAL_opcode: {
      UNPACK(STORE_TILE_BUFFER_GENERAL, v);
      words[0] = v.address;
      words[1] = v.buffer_to_store;
      break;
   }
   }
}

void
pectin_decoder_shaders(const uint8_t *p, uint32_t words[6])
{
   UNPACK(GL_SHADER_STATE_RECORD, v);
   words[0] = v.coordinate_shader_code_address;
   words[1] = v.coordinate_shader_uniforms_address;
   words[2] = v.vertex_shader_code_address;
   words[3] = v.vertex_shader_uniforms_address;
   words[4] = v.fragment_shader_code_address;
   words[5] = v.fragment_shader_uniforms_address;
}

uint32_t
pectin_decoder_attribute(const uint8_t *p)
{
   UNPACK(GL_SHADER_STATE_ATTRIBUTE_RECORD, v);
   return v.address;
}

void
pectin_decoder_geometry(const uint8_t *p, uint32_t words[8])
{
   UNPACK(GEOMETRY_SHADER_STATE_RECORD, v);
   words[0] = v.geometry_bin_mode_shader_code_address;
   words[1] = v.geometry_bin_mode_shader_uniforms_address;
   words[2] = v.geometry_render_mode_shader_code_address;
   words[3] = v.geometry_render_mode_shader_uniforms_address;
   p += V3D71_GEOMETRY_SHADER_STATE_RECORD_length;
   UNPACK(TESSELLATION_GEOMETRY_COMMON_PARAMS, c);
   words[4] = c.geometry_shader_output_format;
   words[5] = c.geometry_shader_instances;
   p += V3D71_TESSELLATION_GEOMETRY_COMMON_PARAMS_length;
   UNPACK(TESSELLATION_GEOMETRY_SHADER_PARAMS, bin);
   words[6] = bin.gs_output_segment_size_in_sectors;
   p += V3D71_TESSELLATION_GEOMETRY_SHADER_PARAMS_length;
   UNPACK(TESSELLATION_GEOMETRY_SHADER_PARAMS, render);
   words[7] = render.gs_output_segment_size_in_sectors;
}

void
pectin_decoder_sampler(const uint8_t *p, uint32_t words[4])
{
   UNPACK(SAMPLER_STATE, v);
   memcpy(&words[0], &v.min_level_of_detail, 4);
   memcpy(&words[1], &v.max_level_of_detail, 4);
   words[2] = v.anisotropy_enable;
   words[3] = v.maximum_anisotropy;
}

void
pectin_decoder_texture(const uint8_t *p, uint32_t words[4])
{
   UNPACK(TEXTURE_SHADER_STATE, v);
   words[0] = v.texture_type;
   words[1] = v.image_width;
   words[2] = v.image_height;
   words[3] = v.texture_base_pointer;
}
#undef UNPACK
