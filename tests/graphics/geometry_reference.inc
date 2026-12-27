/* Texture footprints and coverage at 0ba96e3. Test only. */
/* The part of tex[0] that an image draw or a blur reads, with a pixel around it for the bilinear filter */
static void
reference_read_area(const struct mfws_draw *d, bool blur, struct read_area *a)
{
   const struct mfws_surface *s = &d->tex[0];
   float x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY, dx = 0, dy = 0;
   if (!s->handle || s->next_mix > 0.0f || !d->count)
      return;
   for (unsigned i = 0; i < d->count; i++) {
      const float u = d->verts[i].u0, v = d->verts[i].v0;
      if (!isfinite(u) || !isfinite(v))
         return;
      x0 = fminf(x0, u); x1 = fmaxf(x1, u);
      y0 = fminf(y0, v); y1 = fmaxf(y1, v);
   }
   for (int k = 0; blur && k < d->blur_taps; k++) {
      dx = fmaxf(dx, fabsf(d->blur_off[2 * k]));
      dy = fmaxf(dy, fabsf(d->blur_off[2 * k + 1]));
   }
   const float w = s->width, h = s->height, sx = s->normalized ? w : 1, sy = s->normalized ? h : 1;
   /* coordinates outside read the nearest edge */
   a->rect = (struct mf_rect){ (int)fminf(w - 1, fmaxf(0, floorf((x0 - dx) * sx) - 1)),
                               (int)fminf(h - 1, fmaxf(0, floorf((y0 - dy) * sy) - 1)),
                               (int)fminf(w, fmaxf(1, ceilf((x1 + dx) * sx) + 1)),
                               (int)fminf(h, fmaxf(1, ceilf((y1 + dy) * sy) + 1)) };
   a->of = s;
}

/* The affine UV extrema are at vertices. Include both signs of every
 * tap and one extra pixel on each side for bilinear filtering. Keep
 * the TFU source aligned to 64 bytes and preserve the original pitch. */
static bool
reference_blur_region(const struct mfws_draw *d, struct blur_region *r)
{
   const struct mfws_surface *s = &d->tex[0];
   if (d->blur_taps != 4 || d->blur_sym != 2 || d->dst.width != 64 || d->dst.height != 64 ||
       !s->handle || !s->gpu_clean || !s->normalized || s->fmt != MFWS_FMT_RGBA16F_RAW || !s->linear ||
       ((s->pitch | s->bo_offset) & 63) || !s->width || !s->height ||
       s->width > 8192 || s->height > 8192 || mfws_off("blurtmu"))
      return false;
   float x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY;
   float dx = 0, dy = 0;
   for (unsigned i = 0; i < d->count; i++) {
      if (d->vok && !d->vok[i])
         continue;
      float u = d->verts[i].u0, v = d->verts[i].v0;
      if (!isfinite(u) || !isfinite(v))
         return false;
      x0 = fminf(x0, u); x1 = fmaxf(x1, u);
      y0 = fminf(y0, v); y1 = fmaxf(y1, v);
   }
   for (int k = 0; k < d->blur_taps; k++) {
      dx = fmaxf(dx, fabsf(d->blur_off[2*k]));
      dy = fmaxf(dy, fabsf(d->blur_off[2*k+1]));
   }
   float sx = s->normalized ? s->width : 1, sy = s->normalized ? s->height : 1;
   r->x = (uint32_t)fminf(s->width-1, fmaxf(0, (x0-dx)*sx-1)) & ~7u;
   r->y = (uint32_t)fminf(s->height-1, fmaxf(0, (y0-dy)*sy-1));
   uint32_t endx = (uint32_t)fminf(s->width, fmaxf(1, ceilf((x1+dx)*sx+1)));
   uint32_t endy = (uint32_t)fminf(s->height, fmaxf(1, ceilf((y1+dy)*sy+1)));
   if (endx <= r->x || endy <= r->y)
      return false;
   r->w = endx - r->x;
   r->h = endy - r->y;
   r->size = mf_surface_uif_size_fmt(r->w, r->h, MF_FORMAT_RGBA16F);
   /* 16 bilinear taps on 64x64. Both boards win at 1:1, diverge at 2:1
    * and lose at 4:1. Include the observed +/-3px halo and alignment. */
   return r->w <= 80 && r->h <= 80 && r->size != 0;
}

/* ---- tilecover: which tiles a draw touches, and which it overwrites ----
 * A pass that loads its target used to load and store every tile in the bounding box of its draws. The
 * display pass draws scattered rectangles (three windows and a thin repair copy span 800k pixels and touch
 * 340k), and its first draw, the opaque desktop picture, overwrites what was loaded. Pixel i is written when
 * its centre i + 0.5 lies inside, so a 1/16 pixel margin is far above the rasteriser's 1/256 grid. */
#define COVER_EPS 0.0625f

/* the corner (bit 0: right, bit 1: bottom) vertex v sits on, or -1 */
static int
cover_corner(const struct mfws_vertex *v, const float b[4])
{
   const int x = v->x == b[2] ? 1 : v->x == b[0] ? 0 : -1, y = v->y == b[3] ? 2 : v->y == b[1] ? 0 : -1;
   return x < 0 || y < 0 ? -1 : x + y;
}

static void
reference_cover(const struct mfws_draw *d, uint32_t ntri, bool opaque, int x0, int y0, int x1, int y1)
{
   static struct mf_rect touch[512], full[256];  /* under g_lock */
   uint32_t nt = 0, nf = 0;
   const struct mf_rect all = { x0, y0, x1, y1 };
   if (ntri > 512) {
      mf_job_cover(&g_batch.job, &all, 1, NULL, 0);
      return;
   }
   int prev_miss = -1;        /* the corner the previous triangle leaves out, when it can start a rectangle */
   float pb[4] = { 0 };
   for (uint32_t t = 0; t < ntri; t++) {
      const uint32_t s = d->strip ? t : t * 3;
      if (d->vok && (!d->vok[s] || !d->vok[s + 1] || !d->vok[s + 2])) {
         prev_miss = -1;
         continue;
      }
      const struct mfws_vertex *v = &d->verts[s];
      float b[4] = { v[0].x, v[0].y, v[0].x, v[0].y };
      bool ok = true;
      for (int k = 0; k < 3; k++) {
         ok = ok && fabsf(v[k].x) < 1e6f && fabsf(v[k].y) < 1e6f; /* false for NaN */
         b[0] = fminf(b[0], v[k].x); b[1] = fminf(b[1], v[k].y);
         b[2] = fmaxf(b[2], v[k].x); b[3] = fmaxf(b[3], v[k].y);
      }
      if (!ok) {
         mf_job_cover(&g_batch.job, &all, 1, NULL, 0);
         return;
      }
      struct mf_rect r = { (int)ceilf(b[0] - 0.5f - COVER_EPS), (int)ceilf(b[1] - 0.5f - COVER_EPS),
                           (int)floorf(b[2] - 0.5f + COVER_EPS) + 1, (int)floorf(b[3] - 0.5f + COVER_EPS) + 1 };
      r.x0 = r.x0 > x0 ? r.x0 : x0; r.y0 = r.y0 > y0 ? r.y0 : y0;
      r.x1 = r.x1 < x1 ? r.x1 : x1; r.y1 = r.y1 < y1 ? r.y1 : y1;
      if (r.x0 < r.x1 && r.y0 < r.y1)
         touch[nt++] = r;
      if (!opaque)
         continue;
      /* two triangles on the corners of one box that leave out opposite corners fill the box */
      const int c0 = cover_corner(&v[0], b), c1 = cover_corner(&v[1], b), c2 = cover_corner(&v[2], b);
      int miss = -1;
      if (c0 >= 0 && c1 >= 0 && c2 >= 0 && c0 != c1 && c1 != c2 && c0 != c2 && b[0] < b[2] && b[1] < b[3])
         miss = 6 - c0 - c1 - c2;
      if (miss >= 0 && prev_miss == 3 - miss && !memcmp(b, pb, sizeof(b)) && nf < 256) {
         struct mf_rect f = { (int)ceilf(b[0] - 0.5f + COVER_EPS), (int)ceilf(b[1] - 0.5f + COVER_EPS),
                              (int)floorf(b[2] - 0.5f - COVER_EPS) + 1, (int)floorf(b[3] - 0.5f - COVER_EPS) + 1 };
         f.x0 = f.x0 > x0 ? f.x0 : x0; f.y0 = f.y0 > y0 ? f.y0 : y0;
         f.x1 = f.x1 < x1 ? f.x1 : x1; f.y1 = f.y1 < y1 ? f.y1 : y1;
         if (f.x0 < f.x1 && f.y0 < f.y1)
            full[nf++] = f;
         miss = -1;
      }
      prev_miss = miss;
      memcpy(pb, b, sizeof(pb));
   }
   mf_job_cover(&g_batch.job, touch, nt, full, nf);
}

/* Vertex expansion and scissor from draw_locked at 2da7fdf. Zero means no draw. */
static uint32_t
reference_vertices(const struct mfws_draw *d, uint32_t ntri, float *vp, struct mf_rect *clip)
{
   enum { VERTEX_STRIDE = 40 };
   int x0 = clip->x0, y0 = clip->y0, x1 = clip->x1, y1 = clip->y1;
   const float sx = 2.0f / (float)d->dst.width, sy = 2.0f / (float)d->dst.height;
   uint32_t nv = 0;
   for (uint32_t t = 0; t < ntri; t++) {
      uint32_t i0, i1, i2;
      if (d->strip) {
         i0 = t; i1 = t + 1; i2 = t + 2;
      } else {
         i0 = t * 3; i1 = i0 + 1; i2 = i0 + 2;
      }
      if (d->vok && (!d->vok[i0] || !d->vok[i1] || !d->vok[i2]))
         continue;
      const uint32_t idx[3] = { i0, i1, i2 };
      for (int k = 0; k < 3; k++) {
         const struct mfws_vertex *v = &d->verts[idx[k]];
         float *o = vp + nv * (VERTEX_STRIDE / 4);
         o[0] = v->x * sx - 1.0f;
         o[1] = 1.0f - v->y * sy;
         o[2] = v->u0; o[3] = v->v0; o[4] = v->u1; o[5] = v->v1;
         o[6] = v->r; o[7] = v->g; o[8] = v->b; o[9] = v->a;
         nv++;
      }
   }
   if (!nv)
      return 0;
   /* scissor = clip window cut down to the vertices' bounding box (+1 px), so
    * the job only loads/stores the tiles it can touch */
   {
      float bx0 = 1e30f, by0 = 1e30f, bx1 = -1e30f, by1 = -1e30f;
      for (uint32_t i = 0; i < d->count; i++) {
         if (d->vok && !d->vok[i])
            continue;
         const struct mfws_vertex *v = &d->verts[i];
         if (v->x < bx0) bx0 = v->x;
         if (v->y < by0) by0 = v->y;
         if (v->x > bx1) bx1 = v->x;
         if (v->y > by1) by1 = v->y;
      }
      if (bx0 - 1.0f > (float)x0) x0 = (int)(bx0 - 1.0f);
      if (by0 - 1.0f > (float)y0) y0 = (int)(by0 - 1.0f);
      if (bx1 + 2.0f < (float)x1) x1 = (int)(bx1 + 2.0f);
      if (by1 + 2.0f < (float)y1) y1 = (int)(by1 + 2.0f);
      if (x0 >= x1 || y0 >= y1)
         return 0;
   }
   *clip = (struct mf_rect){x0, y0, x1, y1};
   return nv;
}
