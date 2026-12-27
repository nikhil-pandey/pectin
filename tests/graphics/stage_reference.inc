/* Original mfws.c stage selection at ca71b5d. */
static int
surface_fmt(const struct mfws_surface *s)
{
   if (s->fmt == MFWS_FMT_BGRA8 && s->bpp == 1)
      return MFWS_FMT_R8; /* old callers: bpp 1 = A8 */
   return s->fmt;
}

/* Metal blend factor / operation -> V3D; -1 = not representable */
static int
v3d_factor(int f)
{
   /* V3D_BLEND_FACTOR_* (v3d_packet.xml): ZERO 0, ONE 1, SRC_COLOR 2, INV_SRC_COLOR 3, DST_COLOR 4,
    * INV_DST_COLOR 5, SRC_ALPHA 6, INV_SRC_ALPHA 7, DST_ALPHA 8, INV_DST_ALPHA 9, SRC_ALPHA_SATURATE 14 */
   static const int8_t map[11] = { 0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14 };
   return f >= 0 && f <= 10 ? map[f] : -1;
}

static int
v3d_mode(int op)
{
   /* add, subtract, reverse subtract; min/max are left to the CPU (it scales by the factors) */
   return op >= 0 && op <= 2 ? op : -1; /* V3D_BLEND_MODE_ADD 0, SUB 1, RSUB 2 */
}

static bool
normalise(const struct mfws_draw *d, struct stage_draw *n)
{
   memset(n, 0, sizeof(*n));
   switch (d->fs) {
   case 0:
      n->op = d->op;
      n->in[0] = d->in[0];
      n->in[1] = d->in[1];
      break;
   case MFWS_FS_COLOR: n->op = MFWS_OP_COLOR; break;
   case MFWS_FS_TEX: n->op = MFWS_OP_IMG; n->in[0] = MFWS_IN_TEX; break;
   case MFWS_FS_TEX_ALPHA: n->op = MFWS_OP_IMG; n->in[0] = MFWS_IN_AAAA; break;
   case MFWS_FS_TEX_MASK: n->op = MFWS_OP_MUA; n->in[0] = MFWS_IN_TEX; n->in[1] = MFWS_IN_AAAA; break;
   case MFWS_FS_SHADOW_ALPHA: n->op = MFWS_OP_SHADOW; n->in[0] = MFWS_IN_TEX; break;
   default: return false;
   }
   if (n->op < MFWS_OP_COLOR || n->op >= MFWS_OP_COUNT)
      return false;
   if (d->texfn < 0 || d->texfn > MFWS_TF_CM4 || (d->texfn && n->op != MFWS_OP_IMG))
      return false;
   if (n->op == MFWS_OP_BLUR) {
      if (d->blur_taps < 1 || d->blur_taps > 8 || d->blur_sym < 0 || d->blur_sym > 2)
         return false;
      n->in[0] = MFWS_IN_TEX;
   }
   if (n->op == MFWS_OP_VBLUR) {
      n->in[0] = MFWS_IN_TEX;
      if (n->in[1] != MFWS_IN_TEX && n->in[1] != MFWS_IN_WHT)
         return false;
   }
   if (n->op == MFWS_OP_COPY_CLAMP || n->op == MFWS_OP_CS_CAP_DS || n->op == MFWS_OP_CS_BLUR ||
       n->op == MFWS_OP_HDR_BACKDROP_QUARTER)
      n->in[0] = MFWS_IN_TEX;
   if (n->op == MFWS_OP_GLASS_TEX) {
      if (n->in[0] != MFWS_IN_TEX && n->in[0] != MFWS_IN_WHT)
         return false;
      n->in[1] = MFWS_IN_TEX;
   }
   int stages;
   switch (n->op) {
   case MFWS_OP_COLOR:
   case MFWS_OP_GLASS: stages = 0; break;
   case MFWS_OP_MUA:
   case MFWS_OP_M1A:
   case MFWS_OP_PNC:
   case MFWS_OP_BDS:
   case MFWS_OP_BVC:
   case MFWS_OP_LRP:
   case MFWS_OP_ADD:
   case MFWS_OP_VBLUR:
   case MFWS_OP_GLASS_TEX: stages = 2; break;
   default:
      stages = (n->op == MFWS_OP_IMG && d->texfn == MFWS_TF_CMA) ? 0
             : (n->op == MFWS_OP_IMG && d->texfn == MFWS_TF_MIX) ? 2 : 1;
      break;
   }
   for (int s = 0; s < 2; s++) {
      if (s >= stages)
         n->in[s] = 0;
      if (n->in[s] < 0 || n->in[s] >= MFWS_IN_COUNT)
         return false;
      if (s < stages && mfws_in_textured(n->in[s])) {
         n->ntex = s + 1;
         n->used[s] = true;
         n->fmt[s] = surface_fmt(&d->tex[s]);
      }
   }
   /* a second-stage texture with an untextured first stage still binds texture 0 slot */
   return true;
}

/* Blend, clip and triangle decisions from mfws.c at 0ba96e3. */
static int
reference_raster(const struct mfws_draw *d, struct pectin_raster *out)
{
   const bool xr2p = d->dst.fmt == MFWS_FMT_XR10_2P;
   const bool xr1p = d->dst.fmt == MFWS_FMT_XR10_1P;
   const bool xr = d->dst.fmt == MFWS_FMT_XR10 || xr2p || xr1p;
   const bool f16 = d->dst.fmt == MFWS_FMT_RGBA16F;
   /* blend: the TLB (none / src-over / Metal state with add, sub, rsub), else in the shader */
   struct {
      bool custom;
      int f[6];
   } bl = { false, { 0 } };
   int sb = SB_HW, hw = 0;
   const uint8_t *st = d->blend_state;
   if (d->blend == MFWS_BLEND_STATE)
      for (int k = 0; k < 6; k++)
         if (st[k] > ((k % 3) == 2 ? 4 : 10))
            return 0;
   if (xr || (f16 && d->blend != MFWS_BLEND_NONE)) {
      static const int map[] = { SB_REPLACE, SB_SOVER, SB_STATE, SB_PLUSD, SB_VCM, SB_CDG, SB_SDFU, SB_DRK, SB_ADC };
      sb = map[d->blend];
   } else if (f16) {
      sb = SB_HW;
      hw = 0;
   } else if (d->blend == MFWS_BLEND_PLUS_DARKER) {
      sb = SB_PLUSD;
   } else if (d->blend == MFWS_BLEND_VCM) {
      sb = SB_VCM;
   } else if (d->blend == MFWS_BLEND_CDG) {
      sb = SB_CDG;
   } else if (d->blend == MFWS_BLEND_DRK) {
      sb = SB_DRK;
   } else if (d->blend == MFWS_BLEND_ADC) {
      sb = SB_ADC;
   } else if (d->blend == MFWS_BLEND_STATE) {
      bl.custom = true;
      bl.f[0] = v3d_factor(st[0]); bl.f[1] = v3d_factor(st[1]); bl.f[2] = v3d_mode(st[2]);
      bl.f[3] = v3d_factor(st[3]); bl.f[4] = v3d_factor(st[4]); bl.f[5] = v3d_mode(st[5]);
      for (int k = 0; k < 6; k++)
         if (bl.f[k] < 0)
            bl.custom = false;
      if (bl.custom)
         hw = 1;
      else
         sb = SB_STATE; /* min / max: in the shader */
   } else {
      hw = d->blend == MFWS_BLEND_SOVER;
   }
   /* Metal write mask (R 8, G 4, B 2, A 1) -> V3D per-channel disable bits (shader .r = bit 0);
    * BGR10_XR: the shader keeps masked channels, and alpha does not exist */
   const unsigned wm = d->write_mask ? d->write_mask & 15u : 15u;
   uint8_t wdis = (uint8_t)(((wm & 8u) ? 0 : 1) | ((wm & 4u) ? 0 : 2) | ((wm & 2u) ? 0 : 4) | ((wm & 1u) ? 0 : 8));
   if (xr) {
      if (!(wm & ((xr2p || xr1p) ? 15u : 14u)))
         return 1;
      wdis = 0;
   }
   if (wdis == 15)
      return 1; /* nothing written */

   int x0 = d->clip_x0 < 0 ? 0 : d->clip_x0, y0 = d->clip_y0 < 0 ? 0 : d->clip_y0;
   int x1 = d->clip_x1 > (int)d->dst.width ? (int)d->dst.width : d->clip_x1;
   int y1 = d->clip_y1 > (int)d->dst.height ? (int)d->dst.height : d->clip_y1;
   if (x0 >= x1 || y0 >= y1)
      return 1; /* fully clipped: nothing to draw, same as the CPU path */

   /* triangles */
   uint32_t ntri = 0;
   if (d->count >= 3)
      ntri = d->strip ? d->count - 2 : d->count / 3;
   if (!ntri)
      return 1;
   if (ntri > (512u << 10) / (3 * 40u))
      return 0;
   *out = (struct pectin_raster){.status = PECTIN_DRAW, .sb = sb, .hw = hw, .custom = bl.custom,
                                   .wm = wm, .wdis = wdis, .x0 = x0, .y0 = y0, .x1 = x1, .y1 = y1, .ntri = ntri};
   memcpy(out->f, bl.f, sizeof(bl.f));
   return PECTIN_DRAW;
}
