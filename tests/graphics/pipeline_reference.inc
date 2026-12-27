/* Original pipeline selection from graphics/compositor/mfws.c at 2bcf1b8. Test only. */
#define KEY(op, in0, in1, f0, l0, f1, l1, hw, xr, sb, tf, ex, f16, xr2p, xr1p)                                \
   ((uint64_t)(op) | (uint64_t)(in0) << 5 | (uint64_t)(in1) << 10 | (uint64_t)(f0) << 15 |                    \
    (uint64_t)(l0) << 19 | (uint64_t)(f1) << 20 | (uint64_t)(l1) << 24 | (uint64_t)(hw) << 25 |               \
    (uint64_t)(xr) << 26 | (uint64_t)(sb) << 27 | (uint64_t)(tf) << 31 | (uint64_t)(ex) << 35 |               \
    (uint64_t)(f16) << 40 | (uint64_t)(xr2p) << 41 | (uint64_t)(xr1p) << 42)
#define KEY_CPROG(k, s) ((unsigned)(((k) >> ((s) ? 52 : 47)) & 31u))
static uint32_t g_cprogs[31], g_ncprogs; /* opcode lists seen, under g_lock */
/* Opcode validation from graphics/compositor/mfws.h at 4f4654f. */
static int reference_cprog_ok(uint32_t prog)
{
   for (int k = 0; k < MFWS_CPROG_OPS; k++) {
      const unsigned op = (prog >> (5 * k)) & 31u;
      if (!(op <= 6 || (op >= 13 && op <= 17) || op == 20 || op == MFWS_CP_TONE))
         return 0;
   }
   return 1;
}

static unsigned
cprog_id(uint32_t prog)
{
   if (!prog || !reference_cprog_ok(prog))
      return 0;
   for (uint32_t i = 0; i < g_ncprogs; i++)
      if (g_cprogs[i] == prog)
         return i + 1;
   if (g_ncprogs == sizeof(g_cprogs) / sizeof(g_cprogs[0]))
      return 0;
   g_cprogs[g_ncprogs++] = prog;
   return g_ncprogs;
}

static bool
ycc2p_plain(const float m[12])
{
   return m[0] == m[4] && m[0] == m[8] && m[1] == 0.0f && m[10] == 0.0f;
}

static void
reference_pipeline(const struct mfws_draw *d, struct stage_draw n, int hw, int sb,
                   uint64_t *base, uint64_t *extended, uint32_t *blocks)
{
   const int ntex = n.ntex;
   const int dfmt = d->dst.fmt;
   const bool xr2p = dfmt == MFWS_FMT_XR10_2P;
   const bool xr1p = dfmt == MFWS_FMT_XR10_1P;
   const bool xr = dfmt == MFWS_FMT_XR10 || xr2p || xr1p;
   const bool f16 = dfmt == MFWS_FMT_RGBA16F;
   uint32_t extra = 0u;
   if (n.op == MFWS_OP_BLUR) {
      extra = (d->blur_div_a ? 1u : 0u) | ((uint32_t)d->blur_sym << 1);
   } else if (n.op == MFWS_OP_VBLUR) {
      const uint32_t div = d->vb[2] == 2.0f ? 2u : d->vb[2] == 1.0f ? 1u : 0u;
      const uint32_t fill = (d->vb[9] > 0.0f || d->vb[10] > 0.0f || d->vb[11] > 0.0f) ? 4u : 0u;
      extra = div | fill;
   } else if (n.op == MFWS_OP_COPY_CLAMP) {
      extra = (uint32_t)(d->copy_edge & 7);
      if (extra == 1 && n.fmt[0] == MFWS_FMT_RGBA16F_RAW && !mfws_off("copytrim") &&
          d->copy_rc[0] == 0 && d->copy_rc[1] == 0 && d->copy_rc[2] == (float)(d->tex[0].width - 1) &&
          d->copy_rc[3] == (float)(d->tex[0].height - 1))
         extra = 5;
   } else if (n.op == MFWS_OP_GLASS_TEX) {
      extra = ((n.in[0] == MFWS_IN_TEX) ? 1u : 0u) | (d->glass_cm_ok ? 2u : 0u) |
              ((d->glass_cm_ok && d->glass_mlc > 0.0f) ? 4u : 0u);
   } else if (n.op == MFWS_OP_CS_CAP_DS) {
      extra = (uint32_t)(d->copy_edge & 3);
   } else if (n.op == MFWS_OP_HDR_BACKDROP_QUARTER) {
      extra = (uint32_t)d->copy_edge;
   } else if (n.op == MFWS_OP_CS_BLUR) {
      const uint32_t bm = d->blur_taps == 0 ? 0u : d->blur_taps <= 8 ? 1u
                        : (((d->blur_taps - 100) & 1) ? 2u : 3u);
      extra = bm | (d->blur_div_a ? 4u : 0u);
   }
   const uint64_t key = KEY(n.op, n.in[0], n.in[1], n.fmt[0], n.used[0] && d->tex[0].linear ? 1 : 0, n.fmt[1],
                            n.used[1] && d->tex[1].linear ? 1 : 0, hw, xr, sb, d->texfn, extra, f16, xr2p, xr1p);
   uint64_t cp_key = 0;
   uint32_t cp_blocks = 0;
   for (int t = 0; t < ntex; t++) {
      const struct mfws_surface *s = &d->tex[t];
      const unsigned id = n.used[t] && s->cparams ? cprog_id(s->cprog) : 0;
      if (id) {
         cp_key |= (uint64_t)id << (t ? 52 : 47) | (uint64_t)(s->cclamp != 0) << (t ? 58 : 57);
         cp_blocks++;
      }
   }
   for (int t = 0; t < ntex; t++) {
      const struct mfws_surface *s = &d->tex[t];
      if (n.used[t] && s->linear && mfws_fmt_ycc_planes(n.fmt[t]) &&
          (s->width < 8 || s->height < 2 || s->c_width < 3 || s->c_height < 3 || !ycc2p_plain(s->ycc) || (s->pitch & 3u) || mfws_off("videofilter")))
         cp_key |= 1ull << 59;
      if (n.used[t] && s->next_mix > 0.0f)
         cp_key |= 1ull << (61 + t);
   }
   *base = key;
   *extended = cp_key;
   *blocks = cp_blocks;
}

/* get_pipe in graphics/compositor/mfws.c at 63519a1. Keep the original probe
 * and record the requested slot in place of the native compiler call. */
#define MAX_PIPES 1024
#define KEY_BLEND(k) ((unsigned)(((k) >> 25) & 1u))
#define KEY_XR10(k) ((unsigned)(((k) >> 26) & 1u))
#define KEY_XR2P(k) ((unsigned)(((k) >> 41) & 1u))
#define KEY_ONEPASS (1ull << 60)

struct pipe_slot {
   bool tried, ok;
   uint64_t key;
};
static struct pipe_slot g_pipes[MAX_PIPES];

static uint32_t
reference_cached_pipeline(uint64_t key, bool success, uint32_t *compile_slot)
{
   uint32_t h = (uint32_t)((key * 11400714819323198485ull) >> 54);
   struct pipe_slot *s = NULL;
   for (uint32_t i = 0; i < MAX_PIPES; i++) {
      struct pipe_slot *c = &g_pipes[(h + i) & (MAX_PIPES - 1)];
      if (!c->tried || c->key == key) {
         s = c;
         break;
      }
   }
   if (!s)
      return MAX_PIPES;
   if (!s->tried) {
      s->tried = true;
      s->key = key;
      *compile_slot = (uint32_t)(s - g_pipes);
      s->ok = success;
   }
   return s->ok ? (uint32_t)(s - g_pipes) : MAX_PIPES;
}
