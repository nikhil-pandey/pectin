/* From draw_locked in graphics/compositor/mfws.c at 20fd91c. */
static void
reference_params(struct draw_params *dp, const struct mfws_draw *d, struct stage_draw n,
                 uint64_t cp_key, int sb, uint32_t wm, const uint32_t tex_pitch[2],
                 const uint32_t tex_aoff[2], const uint32_t tex_apitch[2])
{
   const int ntex = n.ntex;
   const uint8_t *st = d->blend_state;
   memset(dp, 0, PARAM_STRIDE);
   for (int t = 0; t < ntex; t++) {
      if (!n.used[t])
         continue;
      const struct mfws_surface *s = &d->tex[t];
      struct tex_params *tp = &dp->tex[t];
      const uint32_t tw = (n.op == MFWS_OP_VBLUR && t == 0) ? (s->width - 1u) : s->width;
      const uint32_t th = (n.op == MFWS_OP_VBLUR && t == 0) ? (s->height - 1u) : s->height;
      tp->sx = s->normalized ? (float)tw : 1.0f;
      tp->sy = s->normalized ? (float)th : 1.0f;
      tp->fw = (float)tw;
      tp->fh = (float)th;
      tp->w = (int32_t)tw;
      tp->h = (int32_t)th;
      tp->pitch = (int32_t)tex_pitch[t];
      if (s->next_mix > 0.0f) {
         dp->next[t] = (struct level_params){ (int32_t)s->next_width, (int32_t)s->next_height, (int32_t)s->next_pitch,
                                              (int32_t)s->next_offset };
         dp->next_mix[t] = s->next_mix;
      }
      dp->alpha_off[t] = (int32_t)tex_aoff[t];
      dp->alpha_pitch[t] = (int32_t)tex_apitch[t];
      if (mfws_fmt_is_ycc(n.fmt[t]))
         memcpy(dp->ycc[t], s->ycc, sizeof(dp->ycc[t]));
      if (mfws_fmt_ycc_planes(n.fmt[t])) {
         dp->ycc2p[t][0] = (float)s->c_width / (float)s->width;
         dp->ycc2p[t][1] = (float)s->c_height / (float)s->height;
         dp->ycc2p[t][2] = (float)(s->c_width - 1u);
         dp->ycc2p[t][3] = (float)(s->c_height - 1u);
         tp->last2 = (int32_t)(((s->width - 1u) * (n.fmt[t] == MFWS_FMT_X420 ? 2u : 1u)) & ~3u) - 4;
      }
   }
   for (int t = 0, k = 1; t < ntex; t++)
      if (KEY_CPROG(cp_key, t))
         memcpy((uint8_t *)dp + PARAM_STRIDE * k++, d->tex[t].cparams, CPROG_BYTES);
   for (int k = 0; k < 6; k++)
      dp->blend[k] = st[k];
   dp->blend[6] = (int32_t)wm;
   if (n.op == MFWS_OP_BVC || n.op == MFWS_OP_VCM) {
      memcpy(dp->vcm, d->vcm, sizeof(dp->vcm));
      memcpy(dp->vcm_p, d->vcm_p, sizeof(dp->vcm_p));
      dp->vcm_ok = d->vcm_ok != 0;
   }
   if (sb == SB_VCM) {
      memcpy(dp->bvcm, d->bvcm, sizeof(dp->bvcm));
      memcpy(dp->bvcm_p, d->bvcm_p, sizeof(dp->bvcm_p));
      dp->bvcm_ok = d->bvcm_ok != 0;
   }
   memcpy(dp->tf, d->tf, sizeof(dp->tf));
   memcpy(dp->st, d->st, sizeof(dp->st));
   memcpy(dp->glass, d->glass, sizeof(dp->glass));
   dp->glass_ok = d->glass_ok != 0;
   if (n.op == MFWS_OP_GLASS_TEX) {
      memcpy(dp->glass_cm, d->glass_cm, sizeof(dp->glass_cm));
      dp->glass_op = d->glass_op;
      dp->glass_mlc = d->glass_mlc;
      dp->glass_cm_ok = d->glass_cm_ok != 0;
      dp->cs_n = 4;
   }
   if (n.op == MFWS_OP_BLUR || n.op == MFWS_OP_CS_CAP_DS || n.op == MFWS_OP_CS_BLUR) {
      memcpy(dp->blur_off, d->blur_off, sizeof(dp->blur_off));
      memcpy(dp->blur_w, d->blur_w, sizeof(dp->blur_w));
      dp->blur_edr = d->blur_edr;
      if (n.op == MFWS_OP_BLUR) {
         dp->cs_n = d->blur_taps;
      } else if (n.op == MFWS_OP_CS_CAP_DS) {
         dp->cs_n = d->copy_edge == 1 ? 4 : 16;
      } else if (n.op == MFWS_OP_CS_BLUR) {
         dp->cs_outside = d->copy_edge ? 1 : 0;
         if (d->blur_taps >= 1 && d->blur_taps <= 8) {
            dp->cs_n = d->blur_taps * 2;
         } else if (d->blur_taps >= 102) {
            int dn = d->blur_taps - 100;
            dp->cs_n = (dn & 1) ? dn : (dn / 2);
            dp->cs_inv_n2 = 1.0f / (float)(dp->cs_n * dp->cs_n);
         }
      }
   }
   if (n.op == MFWS_OP_VBLUR) {
      memcpy(dp->vb, d->vb, sizeof(dp->vb));
      dp->vb_edr = d->vb_edr;
   }
   if (d->texfn == MFWS_TF_CM4) {
      memcpy(dp->hk, d->hk, 20 * sizeof(float));
   } else if (n.op == MFWS_OP_SDF_OUT || n.op == MFWS_OP_SDF_RIM || n.op == MFWS_OP_SDF_DKF) {
      memcpy(dp->hk, d->hk, sizeof(dp->hk));
      dp->sdf_k = d->sdf_k;
   }
   if (n.op == MFWS_OP_COPY_CLAMP || n.op == MFWS_OP_CS_BLUR || n.op == MFWS_OP_HDR_BACKDROP_QUARTER)
      memcpy(dp->copy_rc, d->copy_rc, sizeof(dp->copy_rc));
}

static void
reference_crop(struct draw_params *dp, uint32_t x, uint32_t y, uint32_t w, uint32_t h)
{
   dp->blur_crop[0] = x;
   dp->blur_crop[1] = y;
   dp->blur_crop[2] = 1.0f / w;
   dp->blur_crop[3] = 1.0f / h;
}
