/* Compare the original mfv3d_job.c with Rust using the same retained BOs,
 * shader programs and input bindings, and independent command mappings. */
#include "mfv3d.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "job_packets.h"
#include <stddef.h>
#include <stdlib.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"

#define mf_job_draw reference_draw
#define mf_job_draw_new_bos reference_new_bos
#include "graphics/v3d/mfv3d_job.c"
#undef mf_job_draw_new_bos
#undef mf_job_draw

#define FIELD(name, offset) _Static_assert(offsetof(struct mf_draw, name) == offset, #name)
_Static_assert(sizeof(struct mf_draw) == 1360 && _Alignof(struct mf_draw) == 8, "draw");
_Static_assert(sizeof(struct mf_vertex_buffer) == 16, "vertex binding");
_Static_assert(sizeof(struct mf_draw_rt) == 8, "blend state");
_Static_assert(sizeof(struct mf_stencil_face) == 7, "stencil face");
FIELD(vb, 8);
FIELD(first_vertex, 88);
FIELD(ubo_bo, 96);
FIELD(ubo_offset, 160);
FIELD(textures, 192);
FIELD(num_textures, 960);
FIELD(vp_x, 964);
FIELD(sc_x0, 984);
FIELD(blend_custom, 1000);
FIELD(depth_enable, 1008);
FIELD(depth_bias_factor, 1016);
FIELD(vp_zmin, 1040);
FIELD(stencil_front, 1050);
FIELD(prim_type, 1066);
FIELD(sample_coverage, 1084);
FIELD(index_bo, 1088);
FIELD(base_vertex, 1108);
FIELD(extra_vbs, 1120);
FIELD(attr_vb, 1184);
FIELD(attr_divisor, 1216);
FIELD(rt, 1280);
FIELD(ubos, 1288);
FIELD(ubo_count, 1304);
FIELD(blend_color, 1312);
FIELD(used, 1328);
FIELD(counter_bo, 1344);

static struct v3d_device_info info = { .ver = 71, .clipper_xy_granularity = 64.0f };
static struct mf_device dev = { .devinfo = &info };
static struct mf_bo bos[210];
static struct v3d_vs_prog_data cs, vs;
static struct v3d_fs_prog_data fs;
static struct v3d_gs_prog_data gs_bin, gs;
static struct mf_render_pipeline pipeline;
static struct mf_draw draw;
static unsigned checked;

struct recording {
   struct mf_job job;
   uint8_t bcl[1024], indirect[4096];
};

static struct recording original, port;

static void
begin(struct recording *out, uint32_t bcl_size, uint32_t indirect_size)
{
   struct mf_job *job = &out->job;
   *job = (struct mf_job){
      .dev = &dev, .width = 1920, .height = 1080, .nrt = 8, .msaa = pipeline.msaa,
      .layers = pipeline.has_gs ? 4 : 1, .bcl_bo = bos, .indirect_bo = bos + 1,
      .bos = { bos, bos + 1 }, .bo_count = 2,
      .bcl = { job, bos, out->bcl, out->bcl, bcl_size },
      .indirect = { job, bos + 1, out->indirect, out->indirect, indirect_size },
   };
   memset(out->bcl, 0xa5, sizeof(out->bcl));
   memset(out->indirect, 0xc7, sizeof(out->indirect));
}

static void
start(uint32_t bcl_size, uint32_t indirect_size)
{
   begin(&original, bcl_size, indirect_size);
   begin(&port, bcl_size, indirect_size);
}

static void
compare(bool expected)
{
   struct mf_job *a = &original.job, *b = &port.job;
   const uint32_t before = a->bo_count;
   const uint32_t fresh = reference_new_bos(a, &draw);
   assert(mf_job_draw_new_bos(b, &draw) == fresh);
   assert(reference_draw(a, &draw) == expected);
   assert(mf_job_draw(b, &draw) == expected);
   assert(a->failed == b->failed && a->draw_count == b->draw_count);
   assert(a->counted == b->counted && a->counting == b->counting);
   assert(a->bb_x0 == b->bb_x0 && a->bb_x1 == b->bb_x1);
   assert(a->bb_y0 == b->bb_y0 && a->bb_y1 == b->bb_y1);
   assert(a->bo_count == b->bo_count);
   if (expected)
      assert(a->bo_count == before + fresh);
   for (uint32_t i = 0; i < a->bo_count; i++)
      assert(a->bos[i] == b->bos[i]);
   assert(mf_cl_offset(&a->bcl) == mf_cl_offset(&b->bcl));
   assert(mf_cl_offset(&a->indirect) == mf_cl_offset(&b->indirect));
   assert(!memcmp(original.bcl, port.bcl, sizeof(port.bcl)));
   assert(!memcmp(original.indirect, port.indirect, sizeof(port.indirect)));
   checked++;
}

static void
reset(void)
{
   cs = (struct v3d_vs_prog_data){ .base.threads = 4, .vpm_output_size = 2 };
   vs = (struct v3d_vs_prog_data){ .base.single_seg = true, .vpm_input_size = 1, .vpm_output_size = 5 };
   fs = (struct v3d_fs_prog_data){ .base = { .threads = 4, .single_seg = true }, .num_inputs = 48 };
   gs_bin = (struct v3d_gs_prog_data){ .base.threads = 4 };
   gs = (struct v3d_gs_prog_data){ .base.single_seg = true, .num_invocations = 5 };
   pipeline = (struct mf_render_pipeline){
      .cs = { .bo = bos + 2, .prog_data = &cs.base, .code_offset = 64 },
      .vs = { .bo = bos + 3, .prog_data = &vs.base, .code_offset = 128 },
      .fs = { .bo = bos + 4, .prog_data = &fs.base, .code_offset = 192 },
      .gs_bin = { .bo = bos + 5, .prog_data = &gs_bin.base },
      .gs = { .bo = bos + 6, .prog_data = &gs.base },
      .vpm_bin_As = 2, .vpm_bin_Vc = 3, .vpm_bin_Ve = 4,
      .vpm_As = 5, .vpm_Vc = 6, .vpm_Ve = 7,
      .vpm_bin_Gd = 13, .vpm_bin_Gv = 1, .vpm_Gd = 31, .vpm_Gv = 2,
      .spill_bo = bos + 7, .spill_size_per_thread = 1024,
   };
   draw = (struct mf_draw){
      .pipeline = &pipeline, .first_vertex = 33, .vertex_count = 171,
      .vp_x = 12.25f, .vp_y = -155.125f, .vp_w = 384, .vp_h = 210,
      .blend_color = { 0.5f, -1.0f, 0.123456f, 256.25f },
   };
}

static void
packets(void)
{
   const uint8_t classes[] = { 2, 3, 2, 1, 1, 0 };
   const uint8_t widths[] = { 1, 4, 8, 16 };
   struct mf_draw_rt targets[8];
   for (unsigned i = 0; i < ARRAY_SIZE(targets); i++)
      targets[i] = (struct mf_draw_rt){ i % 3 != 0, i, 8 + i, i % 5, 1 + i, i, i % 4, 15 - i };
   for (unsigned n = 0; n < 512; n++) {
      reset();
      dev.has_draw_index_record = n & 1;
      pipeline.has_gs = n & 2;
      pipeline.msaa = !pipeline.has_gs && (n & 4);
      pipeline.sample_rate = pipeline.msaa && (n & 8);
      pipeline.blend_enable = n & 16;
      draw.prim_type = (n / 4) % ARRAY_SIZE(classes);
      pipeline.gs_prim = classes[draw.prim_type];
      pipeline.vpm_bin_gs_width = widths[(n / 4) % 4];
      pipeline.vpm_gs_width = widths[(n / 8) % 4];
      cs.uses_vid = n & 4;
      cs.uses_iid = n & 8;
      cs.uses_biid = n & 16;
      vs.uses_vid = n & 32;
      vs.uses_iid = n & 64;
      vs.uses_biid = n & 128;
      cs.writes_psiz = vs.writes_psiz = n & 256;
      gs.writes_psiz = gs_bin.writes_psiz = n & 8;
      gs_bin.uses_pid = n & 16;
      gs.uses_pid = n & 32;
      fs.writes_z = n & 4;
      fs.disable_ez = n & 8;
      fs.uses_pid = n & 64;
      fs.uses_center_w = n & 32;
      fs.lock_scoreboard_on_first_thrsw = n & 128;
      fs.uses_implicit_point_line_varyings = n & 256;
      if (n & 16) {
         fs.flat_shade_flags[1] = 0x123456;
         fs.flat_shade_flags[2] = 0x9876;
         fs.noperspective_flags[0] = 0xabcdef;
         fs.centroid_flags[2] = 0x5aa5;
      }
      pipeline.num_vattrs = n % 17;
      draw.vb = (struct mf_vertex_buffer){ bos + 8, 32, 128 };
      for (unsigned i = 0; i < 4; i++)
         draw.extra_vbs[i] = (struct mf_vertex_buffer){ bos + 9 + i, 256 * i, 32 + 4 * i };
      for (unsigned i = 0; i < pipeline.num_vattrs; i++) {
         draw.attr_offsets[i] = 8 * i;
         draw.attr_type[i] = (i + n) % 20;
         draw.attr_divisor[i] = 512 * i;
         draw.attr_vb[i] = (i + n) % 6;
         pipeline.vattr_components[i] = i % 4 + 1;
         cs.vattr_sizes[i] = n & 128 ? i % 5 : 0;
         vs.vattr_sizes[i] = 4 - i % 4;
      }
      draw.rt = n & 8 ? targets : NULL;
      draw.has_blend_color = n & 16;
      draw.blend_custom = n & 32;
      draw.blend_mode_rgb = 3;
      draw.blend_src_a = 8;
      draw.write_disable = 7;
      draw.stencil_enable = n & 4;
      draw.stencil_two_sided = n & 32;
      draw.stencil_front = (struct mf_stencil_face){ 1, 2, 6, 4, 0xaa, 0x55, 0xff };
      draw.stencil_back = (struct mf_stencil_face){ 7, 6, 3, 5, 0x3c, 0xc3, 0x12 };
      draw.depth_enable = n & 16;
      draw.depth_write = n & 32;
      draw.depth_func = (n >> 6) & 7;
      draw.depth_bias_enable = n & 64;
      draw.depth_bias_factor = -2.75f;
      draw.depth_bias_units = 0.125f;
      draw.depth_bias_limit = 12.5f;
      draw.depth_bounds_enable = n & 128;
      draw.depth_bounds_min = 0.15f;
      draw.depth_bounds_max = 0.7f;
      draw.depth_clamp = n & 8;
      draw.has_sample_mask = n & 4;
      draw.sample_mask = 0xb;
      draw.sample_coverage = 0.314159f;
      draw.cull_mode = n % 3;
      draw.front_ccw = n & 8;
      draw.provoking_first = n & 4;
      draw.wireframe = n & 16;
      draw.wirepoints = n & 32;
      draw.opengl_depth = n & 64;
      draw.line_width = n & 4 ? 2.25f : -1.0f;
      draw.point_size = n & 8 ? 1.5f : 0;
      if (n & 128) {
         draw.vp_zmin = 0.875f;
         draw.vp_zmax = 0.125f;
         draw.vp_x = -(float)n - 0.123f;
         draw.vp_h = -128;
      }
      draw.has_scissor = n & 8;
      draw.sc_x0 = 31;
      draw.sc_x1 = 221;
      draw.sc_y1 = 190;
      draw.index_bo = n & 16 ? bos + 13 : NULL;
      draw.index_type = n % 3;
      draw.index_offset = 64;
      draw.index_buffer_size = n & 32 ? 513 : 0;
      draw.primitive_restart = n & 64;
      draw.base_vertex = n & 4 ? -7 : 0;
      draw.instance_count = n & 8 ? 29 : 0;
      draw.first_instance = n & 128 ? 4 : 0;
      draw.counter_bo = n & 32 ? bos + 14 : NULL;
      draw.counter_offset = 256;
      start(1024, 4096);
      compare(true);
      draw.counter_bo = NULL;
      draw.vp_y = 500;
      draw.has_scissor = false;
      compare(true);
   }
}

static void
uniforms(void)
{
   reset();
   enum quniform_contents kinds[] = {
      QUNIFORM_CONSTANT, QUNIFORM_VIEWPORT_X_SCALE, QUNIFORM_VIEWPORT_Y_SCALE,
      QUNIFORM_VIEWPORT_Z_SCALE, QUNIFORM_VIEWPORT_Z_OFFSET, QUNIFORM_BLEND_CONSTANT_R,
      QUNIFORM_BLEND_CONSTANT_G, QUNIFORM_BLEND_CONSTANT_B, QUNIFORM_BLEND_CONSTANT_A,
      QUNIFORM_TMU_CONFIG_P0, QUNIFORM_TMU_CONFIG_P1, QUNIFORM_TEXTURE_WIDTH,
      QUNIFORM_TEXTURE_HEIGHT, QUNIFORM_TEXTURE_DEPTH, QUNIFORM_TEXTURE_ARRAY_SIZE,
      QUNIFORM_TEXTURE_LEVELS, QUNIFORM_TEXTURE_SAMPLES, QUNIFORM_TEXTURE_FIRST_LEVEL,
      QUNIFORM_LINE_WIDTH, QUNIFORM_AA_LINE_WIDTH, QUNIFORM_FB_LAYERS,
      QUNIFORM_SPILL_OFFSET, QUNIFORM_SPILL_SIZE_PER_THREAD, QUNIFORM_UBO_ADDR,
      QUNIFORM_SSBO_OFFSET,
   };
   uint32_t data[ARRAY_SIZE(kinds)] = {
      [0] = 0x7fc0face, [9] = 0x01000005, [10] = 0x01000013, [11] = 0x01000000,
      [23] = 0x02001234, [24] = 2,
   };
   struct mf_bo *ubos[] = { NULL, bos + 30, bos + 31 };
   uint32_t offsets[] = { 0, 32, 48 };
   struct mf_bo *used[] = { bos + 30, bos + 31, bos + 32, bos + 33, bos + 32, bos + 1 };
   struct mf_surface surfaces[MF_MAX_DRAW_TEXTURES];
   for (unsigned i = 0; i < MF_MAX_DRAW_TEXTURES; i++) {
      mf_surface_init_uif(&surfaces[i], bos + 40 + i, 4096, 123 + i, 100 + i, MF_FORMAT_RGBA8_UNORM);
      draw.textures[i].surface = &surfaces[i];
      draw.textures[i].linear_filter = i % 2;
   }
   draw.num_textures = MF_MAX_DRAW_TEXTURES;
   draw.used_count = ARRAY_SIZE(used);
   draw.used = used;
   draw.ubos = ubos;
   draw.ubo_offsets = offsets;
   draw.ubo_count = ARRAY_SIZE(ubos);
   pipeline.has_gs = true;
   pipeline.gs_prim = MF_GS_PRIM_TRIANGLES;
   fs.base.uniforms = (struct v3d_uniform_list){ kinds, data, ARRAY_SIZE(kinds) };
   cs.base.uniforms = vs.base.uniforms = gs.base.uniforms = gs_bin.base.uniforms = fs.base.uniforms;
   start(1024, 4096);
   compare(true);
   draw.ubo_count = 0;
   draw.ubo_bo[1] = bos + 35;
   draw.ubo_offset[1] = 512;
   fs.base.uniforms.count--;
   cs.base.uniforms = vs.base.uniforms = gs.base.uniforms = gs_bin.base.uniforms = fs.base.uniforms;
   start(1024, 4096);
   compare(true);

   /* Failed writes keep the cursor still, and later smaller packets may fit. */
   const unsigned bcl_size = mf_cl_offset(&original.job.bcl);
   for (unsigned size = 0; size < bcl_size; size++) {
      start(size, 4096);
      compare(false);
   }
   const unsigned indirect_size = mf_cl_offset(&original.job.indirect);
   for (unsigned size = 0; size < indirect_size; size += 3) {
      start(1024, size);
      compare(false);
   }
   start(1024, indirect_size);
   compare(true);

   /* Invalid uniforms return early in a partially populated job. */
   draw.ubo_bo[1] = NULL;
   start(1024, 4096);
   compare(false);
   draw.ubo_count = ARRAY_SIZE(ubos);
   fs.base.uniforms.count++;
   ubos[2] = NULL;
   start(1024, 4096);
   compare(false);
   ubos[2] = bos + 31;
   data[23] = 0;
   start(1024, 4096);
   compare(false);
   data[23] = 0x02000000;
   pipeline.spill_bo = NULL;
   start(1024, 4096);
   compare(false);
   draw.num_textures = 1;
   start(1024, 4096);
   compare(false);
   kinds[3] = QUNIFORM_UNIFORM;
   start(1024, 4096);
   compare(false);
}

static void
rejections(void)
{
   reset();
   start(1024, 4096);
   pipeline.msaa = true;
   compare(false);
   reset();
   pipeline.has_gs = true;
   pipeline.gs_prim = MF_GS_PRIM_LINES;
   start(1024, 4096);
   compare(false);
   pipeline.gs_prim = MF_GS_PRIM_TRIANGLES;
   gs_bin.writes_psiz = true;
   start(1024, 4096);
   compare(false);
   reset();
   vs.writes_psiz = true;
   start(1024, 4096);
   compare(false);

   reset();
   struct mf_bo *used[176];
   for (unsigned i = 0; i < ARRAY_SIZE(used); i++)
      used[i] = bos + i + 8;
   used[175] = used[174];
   draw.used = used;
   draw.used_count = ARRAY_SIZE(used);
   start(1024, 4096);
   compare(false);
   pipeline.fs.prog_data = NULL;
   assert(mf_job_draw_new_bos(&port.job, &draw) == reference_new_bos(&original.job, &draw));
}

int
main(void)
{
   for (unsigned i = 0; i < ARRAY_SIZE(bos); i++)
      bos[i] = (struct mf_bo){ .offset = (i + 1) * 0x10000, .handle = i + 1, .size = 65536 };
   bos[30].handle = bos[31].handle;
   bos[32].handle = bos[33].handle = 0;
   packets();
   uniforms();
   rejections();
   printf("PASS %u paired draw encodings, buffer counts and failure states\n", checked);
   return 0;
}
