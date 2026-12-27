/* Original CSD path and packet helpers at 423e26b. The public dispatch
 * entry point is renamed for comparison. Mesa adaptations are covered by
 * third_party/licenses/mesa.txt. */
#define DIV_ROUND_UP_U(a, b) (((a) + (b) - 1) / (b))
#define ALIGN_U(a, b) (((a) + (b) - 1) / (b) * (b))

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

extern uint32_t pectin_v3d_surface_ub_pad(uint32_t height, enum mf_format format);

/* V3D keeps RGBA in the tile buffer. Both texture sampling and tile
 * transfers exchange red and blue at the memory boundary. */
static bool
swap_rb(enum mf_format f)
{
   return f == MF_FORMAT_BGRA8_UNORM || f == MF_FORMAT_BGRA8_SRGB || f == MF_FORMAT_BGR10A2_UNORM ||
          f == MF_FORMAT_BGR5A1;
}

static bool
is_astc(enum mf_format fmt)
{
   return fmt >= MF_FORMAT_ASTC_4X4 && fmt <= MF_FORMAT_ASTC_12X12_SRGB;
}

static bool
is_srgb(enum mf_format fmt)
{
   return fmt == MF_FORMAT_RGBA8_SRGB || fmt == MF_FORMAT_BGRA8_SRGB || fmt == MF_FORMAT_BC1_SRGB ||
          fmt == MF_FORMAT_BC2_SRGB || fmt == MF_FORMAT_BC3_SRGB || fmt == MF_FORMAT_ETC2_RGB8_SRGB ||
          fmt == MF_FORMAT_ETC2_RGB8A1_SRGB || fmt == MF_FORMAT_ETC2_RGBA8_SRGB || fmt >= MF_FORMAT_ASTC_4X4_SRGB;
}

static uint32_t
other_texture_type(enum mf_format fmt)
{
   if (is_astc(fmt))
      return TEXTURE_DATA_FORMAT_ASTC_4X4 + (fmt - MF_FORMAT_ASTC_4X4) % 14;
   switch (fmt) {
   case MF_FORMAT_RGB565:      return TEXTURE_DATA_FORMAT_RGB565;
   case MF_FORMAT_RGBA4:       return TEXTURE_DATA_FORMAT_RGBA4;
   case MF_FORMAT_RGB5A1:      return TEXTURE_DATA_FORMAT_RGB5_A1;
   case MF_FORMAT_BGR5A1:      return TEXTURE_DATA_FORMAT_A1_RGB5;
   case MF_FORMAT_BC1:
   case MF_FORMAT_BC1_SRGB:    return TEXTURE_DATA_FORMAT_BC1;
   case MF_FORMAT_BC2:
   case MF_FORMAT_BC2_SRGB:    return TEXTURE_DATA_FORMAT_BC2;
   case MF_FORMAT_BC3:
   case MF_FORMAT_BC3_SRGB:    return TEXTURE_DATA_FORMAT_BC3;
   case MF_FORMAT_ETC2_RGB8:
   case MF_FORMAT_ETC2_RGB8_SRGB:   return TEXTURE_DATA_FORMAT_RGB8_ETC2;
   case MF_FORMAT_ETC2_RGB8A1:
   case MF_FORMAT_ETC2_RGB8A1_SRGB: return TEXTURE_DATA_FORMAT_RGB8_PUNCHTHROUGH_ALPHA1;
   case MF_FORMAT_ETC2_RGBA8:
   case MF_FORMAT_ETC2_RGBA8_SRGB:  return TEXTURE_DATA_FORMAT_RGBA8_ETC2_EAC;
   case MF_FORMAT_EAC_R11:          return TEXTURE_DATA_FORMAT_R11_EAC;
   case MF_FORMAT_EAC_R11_SNORM:    return TEXTURE_DATA_FORMAT_SIGNED_R11_EAC;
   case MF_FORMAT_EAC_RG11:         return TEXTURE_DATA_FORMAT_RG11_EAC;
   case MF_FORMAT_EAC_RG11_SNORM:   return TEXTURE_DATA_FORMAT_SIGNED_RG11_EAC;
   case MF_FORMAT_RGB9E5:      return TEXTURE_DATA_FORMAT_RGB9_E5;
   case MF_FORMAT_R8_SNORM:    return TEXTURE_DATA_FORMAT_R8_SNORM;
   case MF_FORMAT_RG8_SNORM:   return TEXTURE_DATA_FORMAT_RG8_SNORM;
   case MF_FORMAT_RGBA8_SNORM: return TEXTURE_DATA_FORMAT_RGBA8_SNORM;
   default:                    return TEXTURE_DATA_FORMAT_RGBA8;
   }
}

/* ------------------------------------------------------------------------ */
/* Compute shader dispatch (V3D 7.1 CSD)                                    */
/* ------------------------------------------------------------------------ */

static void
csd_add_bo(struct mf_submit_csd *sub, struct mf_bo *bo, bool writable,
           struct mf_bo **bo_ptrs)
{
   if (!bo)
      return;
   for (uint32_t i = 0; i < sub->bo_handle_count; i++) {
      if (sub->bo_handles[i] == bo->handle) {
         if (i < 64) {
            if (!bo->no_sync)
               sub->bo_pre_nosync_mask &= ~(1ull << i);
            if (writable && !bo->no_sync && !bo->no_post_sync)
               sub->bo_post_nosync_mask &= ~(1ull << i);
         }
         if (bo_ptrs && bo_ptrs[i] && bo->size != ~0u &&
             (bo_ptrs[i]->size == ~0u || bo->size > bo_ptrs[i]->size))
            bo_ptrs[i] = bo;
         return;
      }
   }
   if (sub->bo_handle_count < MF_MAX_JOB_BOS) {
      const uint32_t idx = sub->bo_handle_count++;
      sub->bo_handles[idx] = bo->handle;
      if (bo_ptrs)
         bo_ptrs[idx] = bo;
      if (idx < 64) {
         if (bo->no_sync) {
            sub->bo_pre_nosync_mask |= 1ull << idx;
            sub->bo_post_nosync_mask |= 1ull << idx;
         } else if (!writable || bo->no_post_sync) {
            sub->bo_post_nosync_mask |= 1ull << idx;
         }
      }
   }
}

bool
reference_compute_run(struct mf_device *dev, const struct mf_compute_dispatch *disp)
{
   if (!dev || !dev->ops->submit_csd || !disp || !disp->pipeline || !disp->pipeline->cs.bo)
      return false;
   if (disp->wg_x == 0 || disp->wg_y == 0 || disp->wg_z == 0)
      return true;

   const struct mf_compute_pipeline *p = disp->pipeline;
   const struct v3d_compute_prog_data *cpd = (const void *)p->cs.prog_data;
   const uint32_t num_wgs = disp->wg_x * disp->wg_y * disp->wg_z;
   const uint32_t wg_size = cpd->local_size[0] * cpd->local_size[1] * cpd->local_size[2];
   if (wg_size == 0)
      return false;

   /* uniform stream, then the texture / sampler states: sized for the program (long kernels -
    * CoreImage's 13-tap blurs with their weights inline - need more than 2 KiB of uniforms).
    * Reuse grow-only scratch BOs on dev to avoid per-dispatch kernel BO alloc/civac/MMU-map churn. */
   const uint32_t unif_bytes = ALIGN_U(p->cs.prog_data->uniforms.count * 4u, 256u);
   const uint32_t state_bytes = 2048;
   const uint32_t unif_need = unif_bytes + state_bytes;
   if (!dev->csd_unif_bo || dev->csd_unif_bo->size < unif_need) {
      struct mf_bo *nb = mf_bo_create(dev, unif_need, "csd_unif");
      if (!nb) {
         fprintf(stderr, "mfv3d csd: no uniform buffer (%u bytes)\n", unif_need);
         return false;
      }
      if (dev->csd_unif_bo)
         mf_bo_destroy(dev, dev->csd_unif_bo);
      dev->csd_unif_bo = nb;
   }
   struct mf_bo *unif_bo = dev->csd_unif_bo;
   if (unif_bo && unif_bo->map)
      memset(unif_bo->map, 0, unif_need);

   struct mf_bo *shared_bo = NULL;
   if (cpd->shared_size > 0) {
      /* V3D 7.1 ISA (Mesa nir_to_vir.c): wg_in_mem is masked to (16 - local_bits)
       * bits when wg_size > 1 (local_bits = log2_ceil(max(wg_size, 64)) in 6..8,
       * so at most 1024/512/256 concurrent slots), or 16 bits for wg_size == 1.
       * GPU-side zero-init runs at shader entry, so shared_bo stays unmapped. */
      uint32_t max_slots;
      if (wg_size == 1u) {
         max_slots = 1u << 16;
      } else {
         uint32_t pow2 = 64u;
         while (pow2 < wg_size && pow2 < 256u)
            pow2 <<= 1;
         const uint32_t local_bits = (uint32_t)__builtin_ctz(pow2);
         max_slots = 1u << (16u - local_bits);
      }
      const uint32_t sh_wgs = num_wgs < max_slots ? num_wgs : max_slots;
      const uint32_t sh_sz = ALIGN_U(cpd->shared_size * sh_wgs, 4096u);
      if (!dev->csd_shared_bo || dev->csd_shared_bo->size < sh_sz) {
         struct mf_bo *nb = mf_bo_create_ex(dev, sh_sz, "csd_shared", false);
         if (!nb) {
            fprintf(stderr, "mfv3d csd: no threadgroup memory buffer (%u bytes x %u workgroups)\n",
                    cpd->shared_size, sh_wgs);
            return false;
         }
         if (dev->csd_shared_bo)
            mf_bo_destroy(dev, dev->csd_shared_bo);
         dev->csd_shared_bo = nb;
      }
      shared_bo = dev->csd_shared_bo;
   }

   struct mf_submit_csd sub;
   memset(&sub, 0, sizeof(sub));
   struct mf_bo *csd_bos[MF_MAX_JOB_BOS];
   memset(csd_bos, 0, sizeof(csd_bos));
   csd_add_bo(&sub, p->cs.bo, false, csd_bos);
   csd_add_bo(&sub, unif_bo, false, csd_bos);
   if (shared_bo)
      csd_add_bo(&sub, shared_bo, false, csd_bos);
   if (p->spill_bo)
      csd_add_bo(&sub, p->spill_bo, false, csd_bos);

   /* Emit optional texture/sampler states into the tail of unif_bo (after the uniforms). */
   struct mf_cl state_cl = {
      .job = NULL, .bo = unif_bo,
      .base = (uint8_t *)unif_bo->map + unif_bytes,
      .next = (uint8_t *)unif_bo->map + unif_bytes,
      .size = state_bytes,
   };
   uint32_t tex_state_va[MF_CS_MAX_TEXTURES] = { 0 }, samp_state_va[MF_CS_MAX_TEXTURES] = { 0 };
   for (uint32_t t = 0; t < disp->num_textures && t < MF_CS_MAX_TEXTURES; t++) {
      const struct mf_texture_binding *tb = &disp->textures[t];
      const struct mf_surface *s = tb->surface;
      const uint32_t base = s->bo->offset + s->offset;
      mf_cl_align(&state_cl, 32);
      tex_state_va[t] = unif_bo->offset + unif_bytes + (uint32_t)(state_cl.next - state_cl.base);
      mf_cl_emit_struct(&state_cl, TEXTURE_SHADER_STATE, tex) {
         tex.level_0_is_strictly_uif = s->tiling == MF_TILING_UIF_NO_XOR || s->tiling == MF_TILING_UIF_XOR;
         tex.level_0_xor_enable = s->tiling == MF_TILING_UIF_XOR;
         if (tex.level_0_is_strictly_uif)
            tex.level_0_ub_pad = pectin_v3d_surface_ub_pad(s->height, s->format);
         tex.uif_xor_disable = false;
         tex.extended = tex.level_0_is_strictly_uif;
         tex.base_level = 0;
         tex.max_level = s->levels > 1 && (!tb->sampler_explicit || tb->mip_filter) ? s->levels - 1 : 0;
         bool is_depth = s->format == MF_FORMAT_D32F || s->format == MF_FORMAT_D24S8 ||
                         s->format == MF_FORMAT_D16;
         tex.swizzle_r = SWIZZLE_RED;
         tex.swizzle_g = is_depth ? SWIZZLE_ZERO : SWIZZLE_GREEN;
         tex.swizzle_b = is_depth ? SWIZZLE_ZERO : SWIZZLE_BLUE;
         tex.swizzle_a = is_depth ? SWIZZLE_ONE  : SWIZZLE_ALPHA;
         if (tb->swizzle_explicit) {
            tex.swizzle_r = tb->swizzle[0];
            tex.swizzle_g = tb->swizzle[1];
            tex.swizzle_b = tb->swizzle[2];
            tex.swizzle_a = tb->swizzle[3];
         }
         switch (s->format) {
         case MF_FORMAT_RGBA16F:  tex.texture_type = TEXTURE_DATA_FORMAT_RGBA16F; break;
         case MF_FORMAT_RG16F:    tex.texture_type = TEXTURE_DATA_FORMAT_RG16F; break;
         case MF_FORMAT_R16F:     tex.texture_type = TEXTURE_DATA_FORMAT_R16F; break;
         case MF_FORMAT_RGBA32F:  tex.texture_type = TEXTURE_DATA_FORMAT_RGBA32F; break;
         case MF_FORMAT_RG32F:    tex.texture_type = TEXTURE_DATA_FORMAT_RG32F; break;
         case MF_FORMAT_R32F:     tex.texture_type = TEXTURE_DATA_FORMAT_R32F; break;
         case MF_FORMAT_R8_UNORM: tex.texture_type = TEXTURE_DATA_FORMAT_R8; break;
         case MF_FORMAT_RG8_UNORM: tex.texture_type = TEXTURE_DATA_FORMAT_RG8; break;
         case MF_FORMAT_BGR10A2_UNORM:
         case MF_FORMAT_RGB10A2_UNORM: tex.texture_type = TEXTURE_DATA_FORMAT_RGB10_A2; break;
         case MF_FORMAT_RG11B10F: tex.texture_type = TEXTURE_DATA_FORMAT_R11F_G11F_B10F; break;
         case MF_FORMAT_R32_UINT: tex.texture_type = TEXTURE_DATA_FORMAT_R32UI; break;
         case MF_FORMAT_R8_UINT:  tex.texture_type = TEXTURE_DATA_FORMAT_R8UI; break;
         case MF_FORMAT_D32F:     tex.texture_type = TEXTURE_DATA_FORMAT_DEPTH_COMP32F; break;
         case MF_FORMAT_D24S8:    tex.texture_type = TEXTURE_DATA_FORMAT_DEPTH24_X8; break;
         case MF_FORMAT_D16:      tex.texture_type = TEXTURE_DATA_FORMAT_DEPTH_COMP16; break;
         default:                 tex.texture_type = other_texture_type(s->format); break;
         }
         tex.image_depth = 1;
         tex.image_width = s->width;
         tex.image_height = s->height;
         tex.texture_base_pointer = mf_addr(s->bo, s->offset);
         tex.transfer_func = is_srgb(s->format) ? TRANSFER_FUNC_SRGB : TRANSFER_FUNC_NONE;
         tex.reverse = false;
         tex.r_b_swap = swap_rb(s->format);
         tex.chroma_offset_x = 1;
         tex.chroma_offset_y = 1;
         tex.texture_base_pointer_cb = base >> 6;
         tex.texture_base_pointer_cr = base >> 6;
      }
      mf_cl_align(&state_cl, 32);
      samp_state_va[t] = unif_bo->offset + unif_bytes + (uint32_t)(state_cl.next - state_cl.base);
      mf_cl_emit_struct(&state_cl, SAMPLER_STATE, sampler) {
         sampler.border_color_mode = V3D_BORDER_COLOR_0000;
         sampler.min_filter_nearest = !tb->linear_filter;
         sampler.mag_filter_nearest = !tb->linear_filter;
         sampler.mip_filter_nearest = true;
         sampler.min_level_of_detail = 0.0f;
         sampler.max_level_of_detail = 15.0f;
         sampler.wrap_s = tb->clamp_to_edge ? V3D_WRAP_MODE_CLAMP : V3D_WRAP_MODE_REPEAT;
         sampler.wrap_t = tb->clamp_to_edge ? V3D_WRAP_MODE_CLAMP : V3D_WRAP_MODE_REPEAT;
         sampler.wrap_r = V3D_WRAP_MODE_CLAMP;
         if (tb->sampler_explicit) {
            sampler.border_color_mode = tb->border;
            sampler.min_filter_nearest = !tb->min_linear;
            sampler.mag_filter_nearest = !tb->mag_linear;
            sampler.wrap_s = tb->wrap_s;
            sampler.wrap_t = tb->wrap_t;
            sampler.mip_filter_nearest = tb->mip_filter != 2;
            /* lodMinClamp / lodMaxClamp and maxAnisotropy (v3dvx_device.c pack_sampler_state) */
            sampler.min_level_of_detail = tb->min_lod / 256.0f;
            sampler.max_level_of_detail = tb->max_lod / 256.0f;
            if (tb->max_aniso > 1) {
               sampler.anisotropy_enable = true;
               sampler.maximum_anisotropy = tb->max_aniso > 8 ? 3 : tb->max_aniso > 4 ? 2 : tb->max_aniso > 2 ? 1 : 0;
            }
         }
      }
      csd_add_bo(&sub, s->bo, false, csd_bos);
   }

   /* Write compute uniform stream at offset 0 of unif_bo. */
   const struct v3d_uniform_list *u = &p->cs.prog_data->uniforms;
   uint32_t *uw = (uint32_t *)unif_bo->map;
   const uint32_t wg_counts[3] = { disp->all_x ? disp->all_x : disp->wg_x, disp->all_y ? disp->all_y : disp->wg_y,
                                   disp->all_z ? disp->all_z : disp->wg_z };
   const uint32_t wg_bases[3] = { disp->base_x, disp->base_y, disp->base_z };
   bool ok = u->count * 4 <= unif_bytes;
   if (!ok)
      fprintf(stderr, "mfv3d csd: %u uniforms do not fit %u bytes\n", u->count, unif_bytes);
   for (uint32_t i = 0; ok && i < u->count; i++) {
      const uint32_t data = u->data[i];
      const uint32_t unit = data >> 24, off = data & 0xffffff;
      switch (u->contents[i]) {
      case QUNIFORM_CONSTANT:
         uw[i] = data;
         break;
      case QUNIFORM_UBO_ADDR:
         if (unit == 0 || unit - 1 >= MF_CS_MAX_UBOS || !disp->ubo_bo[unit - 1]) {
            fprintf(stderr, "mfv3d csd: unbound UBO %u\n", unit ? unit - 1 : 0);
            ok = false;
         } else {
            struct mf_bo *bo = disp->ubo_bo[unit - 1];
            csd_add_bo(&sub, bo, false, csd_bos);
            uw[i] = bo->offset + disp->ubo_offset[unit - 1] + off;
         }
         break;
      case QUNIFORM_GET_UBO_SIZE:
         if (data == 0 || data - 1 >= MF_CS_MAX_UBOS || !disp->ubo_bo[data - 1]) {
            fprintf(stderr, "mfv3d csd: size of unbound UBO %u\n", data ? data - 1 : 0);
            ok = false;
         } else {
            uint32_t sz = disp->ubo_size[data - 1];
            uw[i] = sz ? sz : disp->ubo_bo[data - 1]->size - disp->ubo_offset[data - 1];
         }
         break;
      case QUNIFORM_SSBO_OFFSET:
         if (data >= MF_CS_MAX_SSBOS || !disp->ssbo_bo[data]) {
            fprintf(stderr, "mfv3d csd: unbound SSBO %u\n", data);
            ok = false;
         } else {
            struct mf_bo *bo = disp->ssbo_bo[data];
            const bool writable = (data >= 64) || !(disp->ssbo_readonly_mask & (1ull << data));
            csd_add_bo(&sub, bo, writable, csd_bos);
            uw[i] = bo->offset + disp->ssbo_offset[data];
         }
         break;
      case QUNIFORM_GET_SSBO_SIZE:
         if (data >= MF_CS_MAX_SSBOS || !disp->ssbo_bo[data]) {
            fprintf(stderr, "mfv3d csd: size of unbound SSBO %u\n", data);
            ok = false;
         } else {
            uint32_t sz = disp->ssbo_size[data];
            uw[i] = sz ? sz : disp->ssbo_bo[data]->size - disp->ssbo_offset[data];
         }
         break;
      case QUNIFORM_NUM_WORK_GROUPS:
         uw[i] = data < 3 ? wg_counts[data] : 1;
         break;
      case QUNIFORM_WORK_GROUP_BASE:
         uw[i] = data < 3 ? wg_bases[data] : 0;
         break;
      case QUNIFORM_SHARED_OFFSET:
         if (!shared_bo) {
            fprintf(stderr, "mfv3d csd: shared memory used but the program declares none\n");
            ok = false;
         } else {
            uw[i] = shared_bo->offset;
         }
         break;
      case QUNIFORM_SPILL_OFFSET:
         if (!p->spill_bo) {
            fprintf(stderr, "mfv3d csd: spill offset without a spill buffer\n");
            ok = false;
         }
         else
            uw[i] = p->spill_bo->offset;
         break;
      case QUNIFORM_SPILL_SIZE_PER_THREAD:
         uw[i] = p->spill_size_per_thread;
         break;
      case QUNIFORM_TMU_CONFIG_P0:
         if (unit >= disp->num_textures)
            ok = false;
         else
            uw[i] = tex_state_va[unit] | off;
         break;
      case QUNIFORM_TMU_CONFIG_P1:
         if (unit >= disp->num_textures)
            ok = false;
         else
            uw[i] = samp_state_va[unit] | off;
         break;
      case QUNIFORM_TEXTURE_WIDTH:
         uw[i] = unit < disp->num_textures ? disp->textures[unit].surface->width : 1;
         break;
      case QUNIFORM_TEXTURE_HEIGHT:
         uw[i] = unit < disp->num_textures ? disp->textures[unit].surface->height : 1;
         break;
      case QUNIFORM_TEXTURE_DEPTH:
      case QUNIFORM_TEXTURE_ARRAY_SIZE:
      case QUNIFORM_TEXTURE_SAMPLES:
         uw[i] = 1;
         break;
      case QUNIFORM_TEXTURE_LEVELS:
         uw[i] = (unit < disp->num_textures && disp->textures[unit].surface->levels > 1)
                    ? disp->textures[unit].surface->levels : 1;
         break;
      case QUNIFORM_TEXTURE_FIRST_LEVEL:
         uw[i] = 0;
         break;
      default:
         fprintf(stderr, "mfv3d csd: unsupported uniform type %u (data 0x%x)\n",
                 (unsigned)u->contents[i], data);
         ok = false;
         break;
      }
   }

   for (uint32_t i = 0; ok && i < disp->used_count; i++) {
      csd_add_bo(&sub, disp->used[i], disp->used_written, csd_bos);
      ok = false;
      for (uint32_t k = 0; k < sub.bo_handle_count && !ok; k++)
         ok = sub.bo_handles[k] == disp->used[i]->handle;
      if (!ok)
         fprintf(stderr, "mfv3d csd: more than %u buffers\n", MF_MAX_JOB_BOS);
   }

   if (ok) {
      /* Pack V3D 7.1 CSD registers (v3dv_cmd_buffer.c: cmd_buffer_create_csd_job). */
      const uint32_t wgs_per_sg = v3d_csd_choose_workgroups_per_supergroup(
         dev->devinfo, cpd->can_use_supergroups, cpd->base.has_control_barrier, cpd->base.threads,
         num_wgs, wg_size);
      const uint32_t batches_per_sg = DIV_ROUND_UP_U(wgs_per_sg * wg_size, 16);
      const uint32_t whole_sgs = num_wgs / wgs_per_sg;
      const uint32_t rem_wgs = num_wgs - whole_sgs * wgs_per_sg;
      const uint32_t num_batches = batches_per_sg * whole_sgs + DIV_ROUND_UP_U(rem_wgs * wg_size, 16);

      sub.cfg[0] = disp->wg_x << V3D_CSD_CFG012_WG_COUNT_SHIFT;   /* the base: add_group_base() */
      sub.cfg[1] = disp->wg_y << V3D_CSD_CFG012_WG_COUNT_SHIFT;
      sub.cfg[2] = disp->wg_z << V3D_CSD_CFG012_WG_COUNT_SHIFT;
      sub.cfg[3] = ((wgs_per_sg & 0xfu) << V3D_CSD_CFG3_WGS_PER_SG_SHIFT) |
                   ((batches_per_sg - 1u) << V3D_CSD_CFG3_BATCHES_PER_SG_M1_SHIFT) |
                   ((wg_size & 0xffu) << V3D_CSD_CFG3_WG_SIZE_SHIFT) |
                   /* how many supergroups may run at once, less one. 0 (what Mesa leaves here) runs them one
                    * after the other: measured on the Pi 5 (7.1.7), 16x1 groups 46.6 -> 4.6 ms, 16x16 6.6 -> 4.7 */
                   (0x3fu << V3D_CSD_CFG3_MAX_SG_ID_SHIFT);
      /* V3D 7.1.6+ takes exact num_batches (earlier revs took num_batches - 1). */
      sub.cfg[4] = (dev->devinfo->ver > 71 || (dev->devinfo->ver == 71 && dev->devinfo->rev >= 6))
                      ? num_batches : (num_batches - 1u);
      sub.cfg[5] = (p->cs.bo->offset + p->cs.code_offset) |
                   (cpd->base.single_seg ? V3D_CSD_CFG5_SINGLE_SEG : 0u) |
                   (cpd->base.threads == 4 ? V3D_CSD_CFG5_THREADING : 0u);
      sub.cfg[6] = unif_bo->offset;
      sub.cfg7 = 0;

      for (uint32_t i = 0; (disp->not_first || disp->not_last) && i < sub.bo_handle_count && i < 64; i++) {
         if (!csd_bos[i] || !csd_bos[i]->client_mapped)
            continue;
         if (disp->not_first)
            sub.bo_pre_nosync_mask |= 1ull << i;
         if (disp->not_last)
            sub.bo_post_nosync_mask |= 1ull << i;
      }
      {
         uint64_t sb = 0, skb = 0;
         for (uint32_t i = 0; i < sub.bo_handle_count && i < 64; i++) {
            const struct mf_bo *b = csd_bos[i];
            if (!b || (!b->map && !b->client_mapped))
               continue;
            const uint64_t bsz = (b->size && b->size != ~0u) ? (uint64_t)b->size : 0;
            if (sub.bo_pre_nosync_mask & (1ull << i)) skb += bsz; else sb += bsz;
            if (sub.bo_post_nosync_mask & (1ull << i)) skb += bsz; else sb += bsz;
         }
         if (sb || skb)
            mf_perf_record_sync(0, sb, skb, 0, 0);
      }

      ok = dev->ops->submit_csd(dev->backend, &sub);
      if (!ok)
         fprintf(stderr, "mfv3d csd: the kernel refused or failed the job (%u workgroups of %u, %u shared bytes, %u BOs)\n",
                 num_wgs, wg_size, cpd->shared_size, sub.bo_handle_count);
   }

   return ok;
}
