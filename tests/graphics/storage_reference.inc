/* Storage decisions from graphics/compositor/mfws.c at 37aced6.
 * Supply the current clean bit directly and use a private table. */
struct upload_ent {
   uint32_t second_width, second_rows;
   const void *cpu;
   const void *alpha_cpu;
   uint32_t width, height, src_pitch, alpha_src_pitch;
   int fmt;
   struct mf_bo *bo;
   uint32_t off, dst_pitch, alpha_off, alpha_dst_pitch;
};

static struct upload_ent
snapshot(const struct mfws_surface *s, int fmt, struct mf_bo *bo, uint32_t off,
         uint32_t pitch, uint32_t aoff, uint32_t apitch)
{
   const bool second = mfws_fmt_has_plane1(fmt);
   return (struct upload_ent){
      .cpu = s->cpu, .alpha_cpu = second ? s->alpha_cpu : NULL,
      .width = s->width, .height = s->height, .src_pitch = s->pitch,
      .alpha_src_pitch = second ? s->alpha_pitch : 0,
      .second_width = second ? plane1_row_bytes(s, fmt) : 0,
      .second_rows = second ? plane1_rows(s, fmt) : 0,
      .fmt = fmt, .bo = bo, .off = off, .dst_pitch = pitch,
      .alpha_off = aoff, .alpha_dst_pitch = apitch,
   };
}

static bool
same_source(const struct upload_ent *e, const struct mfws_surface *s, int fmt)
{
   return e->bo && e->cpu == s->cpu && e->fmt == fmt &&
          e->width == s->width && e->height == s->height && e->src_pitch == s->pitch &&
          (!mfws_fmt_has_plane1(fmt) ||
           (e->alpha_cpu == s->alpha_cpu && e->alpha_src_pitch == s->alpha_pitch &&
            e->second_width == plane1_row_bytes(s, fmt) && e->second_rows == plane1_rows(s, fmt)));
}

static struct pectin_foreign reference_table;

#define MAX_FOREIGN 40
static struct mf_bo *
reference_bo(const struct mfws_surface *s, bool clean)
{
   for (uint32_t i = 0; i < reference_table.count; i++)
      if (reference_table.buffers[i].handle == s->handle && reference_table.buffers[i].offset == s->va) {
         if (s->len > reference_table.buffers[i].size)
            reference_table.buffers[i].size = s->len;
         if (!clean)
            reference_table.buffers[i].no_sync = false;
         if (reference_table.generations[i] != s->gen)
            reference_table.generations[i] = 0; /* sampled at two contents: record neither */
         return &reference_table.buffers[i];
      }
   if (reference_table.count >= MAX_FOREIGN)
      return NULL;
   reference_table.generations[reference_table.count] = s->gen;
   struct mf_bo *b = &reference_table.buffers[reference_table.count++];
   memset(b, 0, sizeof(*b));
   b->handle = s->handle;
   b->offset = s->va;
   b->size = s->len;
   b->no_sync = clean;
   b->no_post_sync = true;
   b->client_mapped = s->handle != 0;
   b->surface_id = s->surface_id;
   snprintf(b->name, sizeof(b->name), "ws_tex");
   return b;
}

static uint32_t
reference_format(int fmt)
{
   const bool xr_u32 = fmt == MFWS_FMT_XR10 || fmt == MFWS_FMT_XR10_1P || fmt == MFWS_FMT_XR10_2P ||
                       fmt == MFWS_FMT_RG16U;
   return fmt == MFWS_FMT_RGBA8     ? MF_FORMAT_RGBA8_UNORM
          : xr_u32                  ? MF_FORMAT_R32_UINT
          : fmt == MFWS_FMT_RGBA16F ? MF_FORMAT_RGBA16F
          : fmt == MFWS_FMT_BGR10A2 ? MF_FORMAT_BGR10A2_UNORM
                                    : MF_FORMAT_BGRA8_UNORM;
}

static bool
reference_fits(struct mf_bo **bos, unsigned count, struct mf_bo *vb, struct mf_bo *ub)
{
   if (count + 7 <= MF_MAX_JOB_BOS)
      return true;
   bool vertex = true, params = vb != ub;
   for (unsigned i = 0; i < count; ++i) {
      if (bos[i] == vb) vertex = false;
      if (bos[i] == ub) params = false;
   }
   return count + 5 + vertex + params <= MF_MAX_JOB_BOS;
}
