/* mfv3d_job.c - V3D 7.1 draw commands, shader records and uniform streams.
 * Packet sequences follow Mesa (MIT) src/gallium/drivers/v3d/v3dx_draw.c
 * and src/broadcom/vulkan/v3dvx_cmd_buffer.c. Rust handles job setup,
 * rendering lists and compute dispatch in crates/graphics-v3d. */
#include "mfv3d_cl.h"

#include <math.h>
#include <stdlib.h>

#include "broadcom/common/v3d_device_info.h"
#include "broadcom/common/v3d_util.h"
#include "broadcom/compiler/v3d_compiler.h"

/* ------------------------------------------------------------------------ */
/* CL helpers                                                                */
/* ------------------------------------------------------------------------ */

static uint8_t g_scratch[4096];

uint8_t *
mf_cl_reserve(struct mf_cl *cl, uint32_t bytes)
{
   if (mf_cl_offset(cl) + bytes > cl->size || bytes > sizeof(g_scratch)) {
      if (cl->job)
         cl->job->failed = true;
      return g_scratch;
   }
   uint8_t *p = cl->next;
   cl->next += bytes;
   return p;
}

extern uint16_t pectin_v3d_half(float value);

/* ------------------------------------------------------------------------ */
/* Uniform streams                                                           */
/* ------------------------------------------------------------------------ */

struct draw_ctx {
   struct mf_job *job;
   const struct mf_draw *draw;
   float vp_scale[3], vp_translate[3];
   struct mf_addr tex_state[MF_MAX_DRAW_TEXTURES], sampler_state[MF_MAX_DRAW_TEXTURES];
};

static void
emit_reloc_u32(struct mf_cl *cl, struct mf_bo *bo, uint32_t offset)
{
   struct mf_addr a = mf_addr(bo, offset);
   mf_cl_pack_emit_reloc(cl, &a);
   mf_cl_u32(cl, __gen_address_offset(&a));
}

struct new_bos {
   const struct mf_job *job;
   const struct mf_bo *seen[160];
   uint32_t nseen, fresh;
};

static void
note_bo(struct new_bos *nb, const struct mf_bo *bo)
{
   if (!bo)
      return;
   /* the same identity mf_job_add_bo uses */
   for (uint32_t i = 0; i < nb->job->bo_count; i++)
      if (nb->job->bos[i] == bo || (bo->handle && nb->job->bos[i]->handle == bo->handle))
         return;
   for (uint32_t i = 0; i < nb->nseen; i++)
      if (nb->seen[i] == bo || (bo->handle && nb->seen[i]->handle == bo->handle))
         return;
   if (nb->nseen < sizeof(nb->seen) / sizeof(nb->seen[0]))
      nb->seen[nb->nseen++] = bo;
   nb->fresh++;
}

uint32_t
mf_job_draw_new_bos(const struct mf_job *job, const struct mf_draw *draw)
{
   struct new_bos nb;
   nb.job = job;
   nb.nseen = nb.fresh = 0;
   const struct mf_render_pipeline *p = draw->pipeline;
   const struct mf_shader *shaders[5] = { &p->cs, &p->vs, &p->fs, &p->gs_bin, &p->gs };
   for (int s = 0; s < (p->has_gs ? 5 : 3); s++) {
      const struct mf_shader *sh = shaders[s];
      note_bo(&nb, sh->bo);
      if (!sh->prog_data)
         continue;
      /* as write_uniforms */
      const struct v3d_uniform_list *u = &sh->prog_data->uniforms;
      for (uint32_t i = 0; i < u->count; i++) {
         const uint32_t unit = u->data[i] >> 24;
         switch (u->contents[i]) {
         case QUNIFORM_SSBO_OFFSET:
            note_bo(&nb, u->data[i] < draw->ubo_count ? draw->ubos[u->data[i]] : NULL);
            break;
         case QUNIFORM_UBO_ADDR:
            if (unit == 0)
               break;
            if (draw->ubo_count)
               note_bo(&nb, unit - 1 < draw->ubo_count ? draw->ubos[unit - 1] : NULL);
            else
               note_bo(&nb, unit - 1 < 8 ? draw->ubo_bo[unit - 1] : NULL);
            break;
         case QUNIFORM_SPILL_OFFSET:
            note_bo(&nb, p->spill_bo);
            break;
         default:
            break;
         }
      }
   }
   for (uint32_t t = 0; t < draw->num_textures; t++)
      if (draw->textures[t].surface)
         note_bo(&nb, draw->textures[t].surface->bo);
   for (uint32_t i = 0; i < p->num_vattrs; i++) {
      const uint8_t vbslot = draw->attr_vb[i];
      note_bo(&nb, (vbslot >= 1 && vbslot <= 4) ? draw->extra_vbs[vbslot - 1].bo : draw->vb.bo);
   }
   note_bo(&nb, draw->vb.bo);
   note_bo(&nb, draw->index_bo);
   for (uint32_t i = 0; i < draw->used_count; i++)
      note_bo(&nb, draw->used[i]);
   note_bo(&nb, draw->counter_bo);
   return nb.fresh;
}

static bool
write_uniforms(struct draw_ctx *dc, const struct mf_shader *sh, struct mf_addr *out)
{
   struct mf_cl *cl = &dc->job->indirect;
   const struct v3d_uniform_list *u = &sh->prog_data->uniforms;
   const float granularity = dc->job->dev->devinfo->clipper_xy_granularity;

   mf_cl_align(cl, 4);
   *out = mf_cl_address(cl);
   for (uint32_t i = 0; i < u->count; i++) {
      const uint32_t data = u->data[i];
      const uint32_t unit = data >> 24, off = data & 0xffffff;
      float f;
      switch (u->contents[i]) {
      case QUNIFORM_CONSTANT:
         mf_cl_u32(cl, data);
         break;
      case QUNIFORM_BLEND_CONSTANT_R:
      case QUNIFORM_BLEND_CONSTANT_G:
      case QUNIFORM_BLEND_CONSTANT_B:
      case QUNIFORM_BLEND_CONSTANT_A:
         mf_cl_u32(cl, *(const uint32_t *)&dc->draw->blend_color[u->contents[i] - QUNIFORM_BLEND_CONSTANT_R]);
         break;
      case QUNIFORM_VIEWPORT_X_SCALE:
         f = dc->vp_scale[0] * granularity;
         mf_cl_u32(cl, *(uint32_t *)&f);
         break;
      case QUNIFORM_VIEWPORT_Y_SCALE:
         f = dc->vp_scale[1] * granularity;
         mf_cl_u32(cl, *(uint32_t *)&f);
         break;
      case QUNIFORM_VIEWPORT_Z_OFFSET:
         mf_cl_u32(cl, *(uint32_t *)&dc->vp_translate[2]);
         break;
      case QUNIFORM_VIEWPORT_Z_SCALE:
         mf_cl_u32(cl, *(uint32_t *)&dc->vp_scale[2]);
         break;
      case QUNIFORM_SSBO_OFFSET:   /* a vertex function's device buffer has the slot of its UBO */
         if (data >= dc->draw->ubo_count || !dc->draw->ubos[data]) {
            fprintf(stderr, "mfv3d: shader writes unbound buffer %u\n", data);
            return false;
         }
         emit_reloc_u32(cl, dc->draw->ubos[data], dc->draw->ubo_offsets[data]);
         break;
      case QUNIFORM_UBO_ADDR:
         /* unit 0 = push constants (unused by Metal), unit n = UBO n-1 */
         if (dc->draw->ubo_count) {
            if (unit == 0 || unit - 1 >= dc->draw->ubo_count || !dc->draw->ubos[unit - 1]) {
               fprintf(stderr, "mfv3d: shader reads unbound constant buffer %u\n", unit - 1);
               return false;
            }
            emit_reloc_u32(cl, dc->draw->ubos[unit - 1], dc->draw->ubo_offsets[unit - 1] + off);
            break;
         }
         if (unit == 0 || unit - 1 >= 8 || !dc->draw->ubo_bo[unit - 1]) {
            fprintf(stderr, "mfv3d: shader reads unbound constant buffer %u\n", unit - 1);
            return false;
         }
         emit_reloc_u32(cl, dc->draw->ubo_bo[unit - 1], dc->draw->ubo_offset[unit - 1] + off);
         break;
      case QUNIFORM_TMU_CONFIG_P0: {
         if (unit >= dc->draw->num_textures)
            return false;
         /* texture state address | P0 config bits from the compiler */
         struct mf_addr a = dc->tex_state[unit];
         a.offset |= off;
         mf_cl_pack_emit_reloc(cl, &a);
         mf_cl_u32(cl, __gen_address_offset(&a));
         mf_job_add_bo(dc->job, dc->draw->textures[unit].surface->bo);
         break;
      }
      case QUNIFORM_TMU_CONFIG_P1: {
         if (unit >= dc->draw->num_textures)
            return false;
         struct mf_addr a = dc->sampler_state[unit];
         a.offset |= off;
         mf_cl_pack_emit_reloc(cl, &a);
         mf_cl_u32(cl, __gen_address_offset(&a));
         break;
      }
      case QUNIFORM_TEXTURE_WIDTH:
         mf_cl_u32(cl, dc->draw->textures[unit].surface->width);
         break;
      case QUNIFORM_TEXTURE_HEIGHT:
         mf_cl_u32(cl, dc->draw->textures[unit].surface->height);
         break;
      case QUNIFORM_TEXTURE_DEPTH:
      case QUNIFORM_TEXTURE_ARRAY_SIZE:
      case QUNIFORM_TEXTURE_LEVELS:
      case QUNIFORM_TEXTURE_SAMPLES:
         mf_cl_u32(cl, 1);
         break;
      case QUNIFORM_TEXTURE_FIRST_LEVEL:
         mf_cl_u32(cl, 0);
         break;
      case QUNIFORM_LINE_WIDTH:
      case QUNIFORM_AA_LINE_WIDTH:
         f = 1.0f;
         mf_cl_u32(cl, *(uint32_t *)&f);
         break;
      case QUNIFORM_FB_LAYERS:
         /* the layer geometry shader puts a layer past the pass's at 0 (v3d_nir_lower_io) */
         mf_cl_u32(cl, dc->job->layers ? dc->job->layers : 1);
         break;
      case QUNIFORM_SPILL_OFFSET:
         if (!dc->draw->pipeline->spill_bo)
            return false;
         emit_reloc_u32(cl, dc->draw->pipeline->spill_bo, 0);
         break;
      case QUNIFORM_SPILL_SIZE_PER_THREAD:
         mf_cl_u32(cl, dc->draw->pipeline->spill_size_per_thread);
         break;
      default:
         fprintf(stderr, "mfv3d: unsupported uniform type %u (data 0x%x)\n",
                 (unsigned)u->contents[i], data);
         return false;
      }
   }
   return !dc->job->failed;
}

/* ------------------------------------------------------------------------ */
/* Draw                                                                      */
/* ------------------------------------------------------------------------ */

struct texture_offsets { uint32_t texture, sampler; };
extern struct texture_offsets pectin_v3d_texture_state(struct mf_job *job, const struct mf_texture_binding *binding);

static void
emit_texture_state(struct draw_ctx *dc, uint32_t unit)
{
   const struct texture_offsets offsets = pectin_v3d_texture_state(dc->job, &dc->draw->textures[unit]);
   dc->tex_state[unit] = mf_addr(dc->job->indirect.bo, offsets.texture);
   dc->sampler_state[unit] = mf_addr(dc->job->indirect.bo, offsets.sampler);
}

/* Fields shared by GL_SHADER_STATE_RECORD and its 7.1.10+ DRAW_INDEX twin. */
#define FILL_SHADER_RECORD(rec, p, csu, vsu, fsu)                                         \
   do {                                                                                   \
      const struct v3d_vs_prog_data *_cs = (const void *)(p)->cs.prog_data;               \
      const struct v3d_vs_prog_data *_vs = (const void *)(p)->vs.prog_data;               \
      const struct v3d_fs_prog_data *_fs = (const void *)(p)->fs.prog_data;               \
      rec.enable_clipping = true;                                                         \
      rec.fragment_shader_does_z_writes = _fs->writes_z;                                  \
      rec.turn_off_early_z_test = _fs->disable_ez;                                        \
      rec.fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2 =           \
         _fs->uses_center_w;                                                              \
      /* the layer GS of a triangle strip reads the primitive ID (MF_GS_PRIM_TRIANGLE_STRIP) */ \
      rec.any_shader_reads_hardware_written_primitive_id = _fs->uses_pid ||               \
         ((p)->has_gs && (((const struct v3d_gs_prog_data *)(p)->gs.prog_data)->uses_pid || \
                          ((const struct v3d_gs_prog_data *)(p)->gs_bin.prog_data)->uses_pid)); \
      rec.insert_primitive_id_as_first_varying_to_fragment_shader = _fs->uses_pid && !(p)->has_gs; \
      rec.do_scoreboard_wait_on_first_thread_switch = _fs->lock_scoreboard_on_first_thrsw;\
      rec.disable_implicit_point_line_varyings = !_fs->uses_implicit_point_line_varyings; \
      /* [[point_size]]: from the last geometry stage's VPM output, else POINT_SIZE */ \
      rec.point_size_in_shaded_vertex_data = (p)->has_gs                                  \
         ? ((const struct v3d_gs_prog_data *)(p)->gs.prog_data)->writes_psiz : _vs->writes_psiz; \
      rec.enable_sample_rate_shading = (p)->sample_rate;                                  \
      rec.number_of_varyings_in_fragment_shader = _fs->num_inputs;                        \
      rec.coordinate_shader_code_address = mf_addr((p)->cs.bo, (p)->cs.code_offset);      \
      rec.vertex_shader_code_address = mf_addr((p)->vs.bo, (p)->vs.code_offset);          \
      rec.fragment_shader_code_address = mf_addr((p)->fs.bo, (p)->fs.code_offset);        \
      rec.coordinate_shader_input_vpm_segment_size = _cs->vpm_input_size;                 \
      rec.vertex_shader_input_vpm_segment_size = _vs->vpm_input_size;                     \
      rec.coordinate_shader_output_vpm_segment_size = _cs->vpm_output_size;               \
      rec.vertex_shader_output_vpm_segment_size = _vs->vpm_output_size;                   \
      rec.coordinate_shader_uniforms_address = csu;                                       \
      rec.vertex_shader_uniforms_address = vsu;                                           \
      rec.fragment_shader_uniforms_address = fsu;                                         \
      rec.min_coord_shader_input_segments_required_in_play = (p)->vpm_bin_As;             \
      rec.min_vertex_shader_input_segments_required_in_play = (p)->vpm_As;                \
      rec.min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size = \
         (p)->vpm_bin_Ve;                                                                 \
      rec.min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size = \
         (p)->vpm_Ve;                                                                     \
      rec.coordinate_shader_4_way_threadable = _cs->base.threads == 4;                    \
      rec.vertex_shader_4_way_threadable = _vs->base.threads == 4;                        \
      rec.fragment_shader_4_way_threadable = _fs->base.threads == 4;                      \
      rec.coordinate_shader_start_in_final_thread_section = _cs->base.single_seg;         \
      rec.vertex_shader_start_in_final_thread_section = _vs->base.single_seg;             \
      rec.fragment_shader_start_in_final_thread_section = _fs->base.single_seg;           \
      rec.vertex_id_read_by_coordinate_shader = _cs->uses_vid;                            \
      rec.instance_id_read_by_coordinate_shader = _cs->uses_iid;                          \
      rec.vertex_id_read_by_vertex_shader = _vs->uses_vid;                                \
      rec.instance_id_read_by_vertex_shader = _vs->uses_iid;                              \
      rec.base_instance_id_read_by_coordinate_shader = _cs->uses_biid;                    \
      rec.base_instance_id_read_by_vertex_shader = _vs->uses_biid;                        \
   } while (0)

static enum V3D71_Primitive
hw_prim_mode(uint8_t p)
{
   switch (p) {
   case MF_PRIM_TRIANGLE_STRIP: return V3D_PRIM_TRIANGLE_STRIP;
   case MF_PRIM_TRIANGLE_FAN:   return V3D_PRIM_TRIANGLE_FAN;
   case MF_PRIM_LINES:          return V3D_PRIM_LINES;
   case MF_PRIM_LINE_STRIP:     return V3D_PRIM_LINE_STRIP;
   case MF_PRIM_POINTS:         return V3D_PRIM_POINTS;
   default:                     return V3D_PRIM_TRIANGLES;
   }
}

static void
emit_flat_cb(struct mf_cl *bcl, int off, uint32_t v, enum V3D71_Varying_Flags_Action lo,
             enum V3D71_Varying_Flags_Action hi)
{
   mf_cl_emit(bcl, FLAT_SHADE_FLAGS, f) {
      f.varying_offset_v0 = off;
      f.flat_shade_flags_for_varyings_v024 = v;
      f.action_for_flat_shade_flags_of_lower_numbered_varyings = lo;
      f.action_for_flat_shade_flags_of_higher_numbered_varyings = hi;
   }
}

static void
emit_nopersp_cb(struct mf_cl *bcl, int off, uint32_t v, enum V3D71_Varying_Flags_Action lo,
                enum V3D71_Varying_Flags_Action hi)
{
   mf_cl_emit(bcl, NON_PERSPECTIVE_FLAGS, f) {
      f.varying_offset_v0 = off;
      f.non_perspective_flags_for_varyings_v024 = v;
      f.action_for_non_perspective_flags_of_lower_numbered_varyings = lo;
      f.action_for_non_perspective_flags_of_higher_numbered_varyings = hi;
   }
}

static void
emit_centroid_cb(struct mf_cl *bcl, int off, uint32_t v, enum V3D71_Varying_Flags_Action lo,
                 enum V3D71_Varying_Flags_Action hi)
{
   mf_cl_emit(bcl, CENTROID_FLAGS, f) {
      f.varying_offset_v0 = off;
      f.centroid_flags_for_varyings_v024 = v;
      f.action_for_centroid_flags_of_lower_numbered_varyings = lo;
      f.action_for_centroid_flags_of_higher_numbered_varyings = hi;
   }
}

static bool
emit_var_flags(struct mf_cl *bcl, uint32_t n, const uint32_t *flags,
               void (*cb)(struct mf_cl *, int, uint32_t, enum V3D71_Varying_Flags_Action,
                          enum V3D71_Varying_Flags_Action))
{
   bool any = false;
   for (uint32_t i = 0; i < n; i++) {
      if (!flags[i])
         continue;
      if (any)
         cb(bcl, (int)i, flags[i], V3D_VARYING_FLAGS_ACTION_UNCHANGED,
            V3D_VARYING_FLAGS_ACTION_UNCHANGED);
      else if (i == 0)
         cb(bcl, (int)i, flags[i], V3D_VARYING_FLAGS_ACTION_UNCHANGED,
            V3D_VARYING_FLAGS_ACTION_ZEROED);
      else
         cb(bcl, (int)i, flags[i], V3D_VARYING_FLAGS_ACTION_ZEROED,
            V3D_VARYING_FLAGS_ACTION_ZEROED);
      any = true;
   }
   return any;
}

bool
mf_job_draw(struct mf_job *job, const struct mf_draw *draw)
{
   const struct mf_render_pipeline *p = draw->pipeline;
   struct draw_ctx dc = { .job = job, .draw = draw };
   /* a fragment stage compiled for the other sample count would write the wrong TLB samples */
   if (p->msaa != job->msaa) {
      job->failed = true;
      return false;
   }
   /* the layer geometry shader takes in one class of primitives (points, lines, triangles) */
   if (p->has_gs) {
      const uint8_t pt = draw->prim_type;
      const uint8_t cls = pt == MF_PRIM_POINTS ? MF_GS_PRIM_POINTS
                          : pt == MF_PRIM_LINES || pt == MF_PRIM_LINE_STRIP ? MF_GS_PRIM_LINES
                          : pt == MF_PRIM_TRIANGLE_STRIP                     ? MF_GS_PRIM_TRIANGLE_STRIP
                                                                             : MF_GS_PRIM_TRIANGLES;
      if (cls != p->gs_prim) {
         job->failed = true;
         return false;
      }
   }

   /* the record's "point size in shaded vertex data" is one bit for the binning and the
    * rendering VPM layouts: both stages must have the size there, or neither */
   {
      const bool bin_psiz = p->has_gs ? ((const struct v3d_gs_prog_data *)p->gs_bin.prog_data)->writes_psiz
                                      : ((const struct v3d_vs_prog_data *)p->cs.prog_data)->writes_psiz;
      const bool ren_psiz = p->has_gs ? ((const struct v3d_gs_prog_data *)p->gs.prog_data)->writes_psiz
                                      : ((const struct v3d_vs_prog_data *)p->vs.prog_data)->writes_psiz;
      if (bin_psiz != ren_psiz) {
         job->failed = true;
         return false;
      }
   }

   /* Metal viewport: origin top-left, NDC +Y up, depth [zmin,zmax] (default [0,1]).
    * Window y grows downwards in V3D's framebuffer as well, so flip Y. */
   float zmin = draw->vp_zmin, zmax = draw->vp_zmax;
   if (zmin == 0.0f && zmax == 0.0f) {
      zmin = 0.0f;
      zmax = 1.0f;
   }
   dc.vp_scale[0] = draw->vp_w * 0.5f;
   dc.vp_scale[1] = -draw->vp_h * 0.5f;
   dc.vp_scale[2] = zmax - zmin;
   dc.vp_translate[0] = draw->vp_x + draw->vp_w * 0.5f;
   dc.vp_translate[1] = draw->vp_y + draw->vp_h * 0.5f;
   dc.vp_translate[2] = zmin;

   for (uint32_t t = 0; t < draw->num_textures; t++)
      emit_texture_state(&dc, t);

   struct mf_addr fsu, vsu, csu, gsu, gsbu;
   if (!write_uniforms(&dc, &p->fs, &fsu) || !write_uniforms(&dc, &p->vs, &vsu) ||
       !write_uniforms(&dc, &p->cs, &csu))
      return false;
   if (p->has_gs && (!write_uniforms(&dc, &p->gs, &gsu) || !write_uniforms(&dc, &p->gs_bin, &gsbu)))
      return false;

   /* Shader state record + attribute records, 32-byte aligned; a layered pipeline's
    * starts with the geometry shader's record and parameters (v3dvx_cmd_buffer.c
    * cmd_buffer_emit_gl_shader_state: GL_SHADER_STATE_INCLUDING_GS points at them) */
   struct mf_cl *ind = &job->indirect;
   mf_cl_align(ind, 32);
   struct mf_addr rec_addr = mf_cl_address(ind);
   if (p->has_gs) {
      const struct v3d_gs_prog_data *gbd = (const void *)p->gs_bin.prog_data, *grd = (const void *)p->gs.prog_data;
      mf_job_add_bo(job, p->gs_bin.bo);
      mf_job_add_bo(job, p->gs.bo);
      mf_cl_emit_struct(ind, GEOMETRY_SHADER_STATE_RECORD, g) {
         g.geometry_bin_mode_shader_code_address = mf_addr(p->gs_bin.bo, p->gs_bin.code_offset);
         g.geometry_bin_mode_shader_4_way_threadable = gbd->base.threads == 4;
         g.geometry_bin_mode_shader_start_in_final_thread_section = gbd->base.single_seg;
         g.geometry_bin_mode_shader_uniforms_address = gsbu;
         g.geometry_render_mode_shader_code_address = mf_addr(p->gs.bo, p->gs.code_offset);
         g.geometry_render_mode_shader_4_way_threadable = grd->base.threads == 4;
         g.geometry_render_mode_shader_start_in_final_thread_section = grd->base.single_seg;
         g.geometry_render_mode_shader_uniforms_address = gsu;
      }
      mf_cl_emit_struct(ind, TESSELLATION_GEOMETRY_COMMON_PARAMS, c) {
         c.tessellation_type = TESSELLATION_TYPE_TRIANGLE;
         c.tessellation_point_mode = false;
         c.tessellation_edge_spacing = TESSELLATION_EDGE_SPACING_EVEN;
         c.tessellation_clockwise = true;
         c.tessellation_invocations = 1;
         c.geometry_shader_output_format = p->gs_prim == MF_GS_PRIM_POINTS ? GEOMETRY_SHADER_POINTS
                                           : p->gs_prim == MF_GS_PRIM_LINES ? GEOMETRY_SHADER_LINE_STRIP
                                                                            : GEOMETRY_SHADER_TRI_STRIP;
         c.geometry_shader_instances = grd->num_invocations & 0x1f;
      }
      for (int k = 0; k < 2; k++) {   /* bin, then render */
         const uint32_t simd = k ? p->vpm_gs_width : p->vpm_bin_gs_width;
         mf_cl_emit_struct(ind, TESSELLATION_GEOMETRY_SHADER_PARAMS, t) {
            t.tcs_batch_flush_mode = V3D_TCS_FLUSH_MODE_FULLY_PACKED;
            t.per_patch_data_column_depth = 1;
            t.tcs_output_segment_size_in_sectors = 1;
            t.tcs_output_segment_pack_mode = V3D_PACK_MODE_16_WAY;
            t.tes_output_segment_size_in_sectors = 1;
            t.tes_output_segment_pack_mode = V3D_PACK_MODE_16_WAY;
            t.gs_output_segment_size_in_sectors = k ? p->vpm_Gd : p->vpm_bin_Gd;
            t.gs_output_segment_pack_mode = simd == 16 ? V3D_PACK_MODE_16_WAY : simd == 8 ? V3D_PACK_MODE_8_WAY
                                            : simd == 4 ? V3D_PACK_MODE_4_WAY : V3D_PACK_MODE_1_WAY;
            t.tbg_max_patches_per_tcs_batch = 1;
            t.tbg_max_extra_vertex_segs_for_patches_after_first = 0;
            t.tbg_min_tcs_output_segments_required_in_play = 1;
            t.tbg_min_per_patch_data_segments_required_in_play = 1;
            t.tpg_max_patches_per_tes_batch = 1;
            t.tpg_max_vertex_segments_per_tes_batch = 0;
            t.tpg_max_tcs_output_segments_per_tes_batch = 1;
            t.tpg_min_tes_output_segments_required_in_play = 1;
            t.gbg_max_tes_output_vertex_segments_per_gs_batch = k ? p->vpm_Gv : p->vpm_bin_Gv;
            t.gbg_min_gs_output_segments_required_in_play = 1;
         }
      }
   }
   if (job->dev->has_draw_index_record) {
      mf_cl_emit_struct(ind, GL_SHADER_STATE_RECORD_DRAW_INDEX, rec) {
         FILL_SHADER_RECORD(rec, p, csu, vsu, fsu);
      }
   } else {
      mf_cl_emit_struct(ind, GL_SHADER_STATE_RECORD, rec) {
         FILL_SHADER_RECORD(rec, p, csu, vsu, fsu);
      }
   }

   const struct v3d_vs_prog_data *csd = (const void *)p->cs.prog_data;
   const struct v3d_vs_prog_data *vsd = (const void *)p->vs.prog_data;
   const struct v3d_fs_prog_data *fsd = (const void *)p->fs.prog_data;
   const bool cs_uses_builtins = csd->uses_iid || csd->uses_biid || csd->uses_vid;
   bool cs_loaded_any = false;
   uint32_t num_attrs = 0;
   for (uint32_t i = 0; i < p->num_vattrs; i++) {
      const uint8_t vbslot = draw->attr_vb[i];
      const struct mf_vertex_buffer *vb =
         (vbslot >= 1 && vbslot <= 4) ? &draw->extra_vbs[vbslot - 1] : &draw->vb;
      if (vb->bo)
         mf_job_add_bo(job, vb->bo);
      mf_cl_emit_struct(ind, GL_SHADER_STATE_ATTRIBUTE_RECORD, attr) {
         attr.address = mf_addr(vb->bo, vb->offset + draw->attr_offsets[i]);
         attr.vec_size = p->vattr_components[i] & 3;   /* 0 encodes 4 */
         switch (draw->attr_type[i]) {
         case MF_ATTR_HALF:
            attr.type = ATTRIBUTE_HALF_FLOAT;
            break;
         case MF_ATTR_UBYTE_NORM:
         case MF_ATTR_BYTE_NORM:
         case MF_ATTR_UBYTE:
         case MF_ATTR_BYTE:
         case MF_ATTR_UBYTE_SCALED:
         case MF_ATTR_BYTE_SCALED:
            attr.type = ATTRIBUTE_BYTE;
            break;
         case MF_ATTR_USHORT_NORM:
         case MF_ATTR_SHORT_NORM:
         case MF_ATTR_USHORT:
         case MF_ATTR_SHORT:
         case MF_ATTR_USHORT_SCALED:
         case MF_ATTR_SHORT_SCALED:
            attr.type = ATTRIBUTE_SHORT;
            break;
         case MF_ATTR_UINT:
         case MF_ATTR_INT:
         case MF_ATTR_UINT_SCALED:
         case MF_ATTR_INT_SCALED:
            attr.type = ATTRIBUTE_INT;
            break;
         case MF_ATTR_UINT2101010_NORM:
         case MF_ATTR_INT2101010_NORM:
            attr.type = ATTRIBUTE_INT2_10_10_10;
            break;
         default:
            attr.type = ATTRIBUTE_FLOAT;
            break;
         }
         switch (draw->attr_type[i]) {
         case MF_ATTR_BYTE: case MF_ATTR_BYTE_SCALED: case MF_ATTR_BYTE_NORM:
         case MF_ATTR_SHORT: case MF_ATTR_SHORT_SCALED: case MF_ATTR_SHORT_NORM:
         case MF_ATTR_INT: case MF_ATTR_INT_SCALED: case MF_ATTR_INT2101010_NORM:
            attr.signed_int_type = true;
            break;
         }
         switch (draw->attr_type[i]) {
         case MF_ATTR_UBYTE: case MF_ATTR_BYTE: case MF_ATTR_USHORT: case MF_ATTR_SHORT:
         case MF_ATTR_UINT: case MF_ATTR_INT:
            attr.read_as_int_uint = true;
            break;
         case MF_ATTR_UBYTE_NORM: case MF_ATTR_BYTE_NORM: case MF_ATTR_USHORT_NORM: case MF_ATTR_SHORT_NORM:
         case MF_ATTR_UINT2101010_NORM: case MF_ATTR_INT2101010_NORM:
            attr.normalized_int_type = true;
            break;
         }
         attr.stride = vb->stride;
         attr.instance_divisor = draw->attr_divisor[i];
         attr.maximum_index = 0xffffff;
         attr.number_of_values_read_by_coordinate_shader = csd->vattr_sizes[i];
         attr.number_of_values_read_by_vertex_shader = vsd->vattr_sizes[i];
         /* GFXH-930 / GFXH-1602 workarounds, as in v3dx_draw.c */
         if (csd->vattr_sizes[i])
            cs_loaded_any = true;
         if (i == 0 && cs_uses_builtins && !cs_loaded_any) {
            attr.number_of_values_read_by_coordinate_shader = 1;
            cs_loaded_any = true;
         } else if (i == p->num_vattrs - 1 && !cs_loaded_any) {
            attr.number_of_values_read_by_coordinate_shader = 1;
            cs_loaded_any = true;
         }
      }
      num_attrs++;
   }
   if (num_attrs == 0) {
      mf_cl_emit_struct(ind, GL_SHADER_STATE_ATTRIBUTE_RECORD, attr) {
         attr.address = mf_addr(job->indirect_bo, 0);
         attr.type = ATTRIBUTE_FLOAT;
         attr.vec_size = 1;
         attr.number_of_values_read_by_coordinate_shader = 1;
         attr.number_of_values_read_by_vertex_shader = 1;
      }
      num_attrs = 1;
   }
   if (draw->vb.bo)
      mf_job_add_bo(job, draw->vb.bo);
   for (uint32_t i = 0; i < draw->used_count; i++)
      mf_job_add_bo(job, draw->used[i]);

   /* Per-draw binning state (v3dvx_cmd_buffer.c / v3dx_emit.c subsets). */
   struct mf_cl *bcl = &job->bcl;
   mf_cl_emit(bcl, CFG_BITS, cfg) {
      cfg.enable_forward_facing_primitive = draw->cull_mode != MF_CULL_FRONT;
      cfg.enable_reverse_facing_primitive = draw->cull_mode != MF_CULL_BACK;
      /* V3D evaluates winding in bottom-left (+Y up) space while Metal/Vulkan use
       * top-left (+Y down), so the bit is inverted (same as v3dvx_cmd_buffer.c). */
      cfg.clockwise_primitives = draw->front_ccw;
      cfg.direct3d_provoking_vertex = draw->provoking_first;
      cfg.direct3d_wireframe_triangles_mode = draw->wireframe;
      cfg.direct3d_point_fill_mode = draw->wirepoints;
      cfg.z_clipping_mode = draw->opengl_depth ? V3D_Z_CLIP_MODE_MIN_ONE_TO_ONE : V3D_Z_CLIP_MODE_ZERO_TO_ONE;
      cfg.z_clamp_mode = draw->depth_clamp;
      cfg.enable_depth_offset = draw->depth_bias_enable;
      cfg.depth_test_function = draw->depth_enable ? (enum V3D71_Compare_Function)draw->depth_func
                                                   : V3D_COMPARE_FUNC_ALWAYS;
      cfg.z_updates_enable = draw->depth_enable && draw->depth_write;
      cfg.depth_bounds_test_enable = draw->depth_bounds_enable;
      cfg.stencil_enable = draw->stencil_enable;
      /* 4x passes rasterise at the sample positions; oversampling needs the perpendicular
       * end-cap line rule (v3dvx_pipeline.c pack_cfg_bits: diamond-exit does not support it) */
      cfg.rasterizer_oversample_mode = job->msaa ? 1 : 0;
      if (job->msaa)
         cfg.line_rasterization = V3D_LINE_RASTERIZATION_PERP_END_CAPS;
      cfg.blend_enable = p->blend_enable;
      if (draw->rt) {
         cfg.blend_enable = false;
         for (uint32_t i = 0; i < job->nrt; i++)
            cfg.blend_enable |= draw->rt[i].blend;
      }
   }
   if (draw->stencil_enable) {
      const int passes = draw->stencil_two_sided ? 2 : 1;
      for (int s = 0; s < passes; s++) {
         const struct mf_stencil_face *sf = s == 0 ? &draw->stencil_front : &draw->stencil_back;
         mf_cl_emit(bcl, STENCIL_CFG, st) {
            st.front_config = !draw->stencil_two_sided || s == 0;
            st.back_config = !draw->stencil_two_sided || s == 1;
            st.stencil_test_function = (enum V3D71_Compare_Function)sf->func;
            st.stencil_test_fail_op = (enum V3D71_Stencil_Op)sf->fail_op;
            st.depth_test_fail_op = (enum V3D71_Stencil_Op)sf->depth_fail_op;
            st.stencil_pass_op = (enum V3D71_Stencil_Op)sf->pass_op;
            st.stencil_test_mask = sf->compare_mask;
            st.stencil_write_mask = sf->write_mask;
            st.stencil_ref_value = sf->ref;
         }
      }
   }
   if (draw->rt) {
      /* general pass: per target write masks and blend state */
      uint32_t disable = 0, blend_mask = 0;
      for (uint32_t i = 0; i < job->nrt; i++) {
         disable |= (uint32_t)(~draw->rt[i].write_mask & 0xf) << (4 * i);
         if (draw->rt[i].blend)
            blend_mask |= 1u << i;
      }
      mf_cl_emit(bcl, COLOR_WRITE_MASKS, mask) {
         mask.mask = disable;
      }
      mf_cl_emit(bcl, BLEND_ENABLES, en) {
         en.mask = blend_mask;
      }
      for (uint32_t i = 0; i < job->nrt; i++) {
         if (!draw->rt[i].blend)
            continue;
         const struct mf_draw_rt *r = &draw->rt[i];
         mf_cl_emit(bcl, BLEND_CFG, b) {
            b.render_target_mask = 1u << i;
            b.color_blend_mode = r->mode_rgb;
            b.color_blend_src_factor = r->src_rgb;
            b.color_blend_dst_factor = r->dst_rgb;
            b.alpha_blend_mode = r->mode_a;
            b.alpha_blend_src_factor = r->src_a;
            b.alpha_blend_dst_factor = r->dst_a;
         }
      }
      if (blend_mask && draw->has_blend_color) {
         mf_cl_emit(bcl, BLEND_CONSTANT_COLOR, color) {
            color.red_f16 = pectin_v3d_half(draw->blend_color[0]);
            color.green_f16 = pectin_v3d_half(draw->blend_color[1]);
            color.blue_f16 = pectin_v3d_half(draw->blend_color[2]);
            color.alpha_f16 = pectin_v3d_half(draw->blend_color[3]);
         }
      }
   } else {
   mf_cl_emit(bcl, COLOR_WRITE_MASKS, mask) {
      mask.mask = draw->write_disable & 0xf;   /* bits disable writes */
   }
   mf_cl_emit(bcl, BLEND_ENABLES, en) {
      en.mask = p->blend_enable ? 0x1 : 0x0;
   }
   if (p->blend_enable && draw->blend_custom) {
      mf_cl_emit(bcl, BLEND_CFG, b) {
         b.render_target_mask = 0x1;
         b.color_blend_mode = draw->blend_mode_rgb;
         b.color_blend_src_factor = draw->blend_src_rgb;
         b.color_blend_dst_factor = draw->blend_dst_rgb;
         b.alpha_blend_mode = draw->blend_mode_a;
         b.alpha_blend_src_factor = draw->blend_src_a;
         b.alpha_blend_dst_factor = draw->blend_dst_a;
      }
   } else if (p->blend_enable) {
      /* premultiplied source-over, the WindowServer compositing default */
      mf_cl_emit(bcl, BLEND_CFG, b) {
         b.render_target_mask = 0x1;
         b.color_blend_mode = V3D_BLEND_MODE_ADD;
         b.color_blend_src_factor = V3D_BLEND_FACTOR_ONE;
         b.color_blend_dst_factor = V3D_BLEND_FACTOR_INV_SRC_ALPHA;
         b.alpha_blend_mode = V3D_BLEND_MODE_ADD;
         b.alpha_blend_src_factor = V3D_BLEND_FACTOR_ONE;
         b.alpha_blend_dst_factor = V3D_BLEND_FACTOR_INV_SRC_ALPHA;
      }
   }
   }
   if (draw->counter_bo || job->counting) {
      if (draw->counter_bo) {
         mf_job_add_bo(job, draw->counter_bo);
         job->counted = true;
      }
      mf_cl_emit(bcl, OCCLUSION_QUERY_COUNTER, counter) {
         if (draw->counter_bo)
            counter.address = mf_addr(draw->counter_bo, draw->counter_offset);
      }
      job->counting = draw->counter_bo != NULL;
   }
   /* Sample coverage mask: the hardware does not reset it to "all samples",
    * so without this packet every fragment is masked out (v3dvx_cmd_buffer.c
    * cmd_buffer_emit_sample_state, v3dx_emit.c: mask 0xf when not MSAA). */
   mf_cl_emit(bcl, SAMPLE_STATE, ss) {
      ss.coverage = draw->has_sample_mask ? draw->sample_coverage : 1.0f;
      ss.mask = draw->has_sample_mask ? draw->sample_mask : 0xf;
   }
   if (draw->depth_bounds_enable) {
      mf_cl_emit(bcl, DEPTH_BOUNDS_TEST_LIMITS, b) {
         b.lower_test_limit = draw->depth_bounds_min;
         b.upper_test_limit = draw->depth_bounds_max;
      }
   }
   mf_cl_emit(bcl, DEPTH_OFFSET, d) {
      d.depth_offset_factor = draw->depth_bias_enable ? draw->depth_bias_factor : 0.0f;
      d.depth_offset_units = draw->depth_bias_enable ? draw->depth_bias_units : 0.0f;
      d.limit = draw->depth_bias_enable ? draw->depth_bias_limit : 0.0f;
   }
   if (!emit_var_flags(bcl, ARRAY_SIZE(fsd->flat_shade_flags), fsd->flat_shade_flags, emit_flat_cb))
      mf_cl_emit(bcl, ZERO_ALL_FLAT_SHADE_FLAGS, f);
   if (!emit_var_flags(bcl, ARRAY_SIZE(fsd->noperspective_flags), fsd->noperspective_flags, emit_nopersp_cb))
      mf_cl_emit(bcl, ZERO_ALL_NON_PERSPECTIVE_FLAGS, f);
   if (!emit_var_flags(bcl, ARRAY_SIZE(fsd->centroid_flags), fsd->centroid_flags, emit_centroid_cb))
      mf_cl_emit(bcl, ZERO_ALL_CENTROID_FLAGS, f);

   /* scissor = viewport clamped to the framebuffer, and to the draw's scissor */
   const float fx0 = fminf(draw->vp_x, draw->vp_x + draw->vp_w), fy0 = fminf(draw->vp_y, draw->vp_y + draw->vp_h);
   uint32_t x0 = fx0 > 0 ? (uint32_t)fx0 : 0;
   uint32_t y0 = fy0 > 0 ? (uint32_t)fy0 : 0;
   const float fx1 = fminf(fmaxf(draw->vp_x, draw->vp_x + draw->vp_w), (float)job->width);
   const float fy1 = fminf(fmaxf(draw->vp_y, draw->vp_y + draw->vp_h), (float)job->height);
   uint32_t x1 = fx1 > 0.0f ? (uint32_t)fx1 : 0;
   uint32_t y1 = fy1 > 0.0f ? (uint32_t)fy1 : 0;
   if (draw->has_scissor) {
      if (draw->sc_x0 > x0) x0 = draw->sc_x0;
      if (draw->sc_y0 > y0) y0 = draw->sc_y0;
      if (draw->sc_x1 < x1) x1 = draw->sc_x1;
      if (draw->sc_y1 < y1) y1 = draw->sc_y1;
   }
   if (x1 > x0 && y1 > y0) {
      if (job->bb_x1 <= job->bb_x0 || job->bb_y1 <= job->bb_y0) {
         job->bb_x0 = x0; job->bb_y0 = y0; job->bb_x1 = x1; job->bb_y1 = y1;
      } else {
         if (x0 < job->bb_x0) job->bb_x0 = x0;
         if (y0 < job->bb_y0) job->bb_y0 = y0;
         if (x1 > job->bb_x1) job->bb_x1 = x1;
         if (y1 > job->bb_y1) job->bb_y1 = y1;
      }
   }
   mf_cl_emit(bcl, CLIP_WINDOW, clip) {
      clip.clip_window_left_pixel_coordinate = x0;
      clip.clip_window_bottom_pixel_coordinate = y0;
      clip.clip_window_width_in_pixels = x1 > x0 ? x1 - x0 : 0;
      clip.clip_window_height_in_pixels = y1 > y0 ? y1 - y0 : 0;
   }
   mf_cl_emit(bcl, CLIPPER_XY_SCALING, clip) {
      clip.viewport_half_width_in_1_64th_of_pixel = dc.vp_scale[0] * 64.0f;
      clip.viewport_half_height_in_1_64th_of_pixel = dc.vp_scale[1] * 64.0f;
   }
   mf_cl_emit(bcl, CLIPPER_Z_SCALE_AND_OFFSET, clip) {
      clip.viewport_z_offset_zc_to_zs = dc.vp_translate[2];
      clip.viewport_z_scale_zc_to_zs = dc.vp_scale[2];
   }
   mf_cl_emit(bcl, CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, clip) {
      const float near = draw->opengl_depth ? 2.0f * zmin - zmax : zmin;
      clip.minimum_zw = fminf(near, zmax);
      clip.maximum_zw = fmaxf(near, zmax);
   }
   mf_cl_emit(bcl, VIEWPORT_OFFSET, vp) {
      float fx = dc.vp_translate[0], fy = dc.vp_translate[1];
      int32_t cx = 0, cy = 0;
      if (fx < 0) { int32_t b = (int32_t)ceilf(-fx / 64.0f); fx += 64.0f * b; cx -= b; }
      if (fy < 0) { int32_t b = (int32_t)ceilf(-fy / 64.0f); fy += 64.0f * b; cy -= b; }
      vp.fine_x = fx; vp.fine_y = fy; vp.coarse_x = cx; vp.coarse_y = cy;
   }
   mf_cl_emit(bcl, POINT_SIZE, ps) {
      ps.point_size = draw->point_size > 0.0f ? draw->point_size : 1.0f;
   }
   mf_cl_emit(bcl, LINE_WIDTH, lw) {
      lw.line_width = draw->line_width > 0.0f ? draw->line_width : 1.0f;
   }
   mf_cl_emit(bcl, VCM_CACHE_SIZE, vcm) {
      vcm.number_of_16_vertex_batches_for_binning = p->vpm_bin_Vc;
      vcm.number_of_16_vertex_batches_for_rendering = p->vpm_Vc;
   }
   if (p->has_gs) {
      mf_cl_emit(bcl, GL_SHADER_STATE_INCLUDING_GS, state) {
         state.address = rec_addr;
         state.number_of_attribute_arrays = num_attrs;
      }
   } else {
      mf_cl_emit(bcl, GL_SHADER_STATE, state) {
         state.address = rec_addr;
         state.number_of_attribute_arrays = num_attrs;
      }
   }
   const enum V3D71_Primitive prim_mode = hw_prim_mode(draw->prim_type);
   const uint32_t ninst = draw->instance_count > 1 ? draw->instance_count : 1;
   if (draw->base_vertex != 0 || draw->first_instance != 0) {
      mf_cl_emit(bcl, BASE_VERTEX_BASE_INSTANCE, bv) {
         bv.base_vertex = (uint32_t)draw->base_vertex;
         bv.base_instance = draw->first_instance;
      }
   }
   if (draw->index_bo) {
      mf_job_add_bo(job, draw->index_bo);
      const uint32_t ib_size = draw->index_buffer_size
         ? draw->index_buffer_size
         : (draw->index_bo->size > draw->index_offset ? draw->index_bo->size - draw->index_offset : 0);
      mf_cl_emit(bcl, INDEX_BUFFER_SETUP, ib) {
         ib.address = mf_addr(draw->index_bo, draw->index_offset);
         ib.size = ib_size;
      }
      const uint32_t idx_bytes = draw->index_type == MF_INDEX_U32 ? 4u
                               : (draw->index_type == MF_INDEX_U8 ? 1u : 2u);
      const uint32_t hw_idx_type = draw->index_type == MF_INDEX_U32 ? INDEX_TYPE_32_BIT
                                 : (draw->index_type == MF_INDEX_U8 ? INDEX_TYPE_8_BIT : INDEX_TYPE_16_BIT);
      if (ninst > 1) {
         mf_cl_emit(bcl, INDEXED_INSTANCED_PRIM_LIST, prim) {
            prim.mode = prim_mode;
            prim.index_type = hw_idx_type;
            prim.index_offset = draw->first_vertex * idx_bytes;
            prim.instance_length = draw->vertex_count;
            prim.number_of_instances = ninst;
            prim.enable_primitive_restarts = draw->primitive_restart;
         }
      } else {
         mf_cl_emit(bcl, INDEXED_PRIM_LIST, prim) {
            prim.mode = prim_mode;
            prim.index_type = hw_idx_type;
            prim.index_offset = draw->first_vertex * idx_bytes;
            prim.length = draw->vertex_count;
            prim.enable_primitive_restarts = draw->primitive_restart;
         }
      }
   } else if (ninst > 1) {
      mf_cl_emit(bcl, VERTEX_ARRAY_INSTANCED_PRIMS, prim) {
         prim.mode = prim_mode;
         prim.index_of_first_vertex = draw->first_vertex;
         prim.instance_length = draw->vertex_count;
         prim.number_of_instances = ninst;
      }
   } else {
      mf_cl_emit(bcl, VERTEX_ARRAY_PRIMS, prim) {
         prim.mode = prim_mode;
         prim.index_of_first_vertex = draw->first_vertex;
         prim.length = draw->vertex_count;
      }
   }
   job->draw_count++;
   return !job->failed;
}
