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
