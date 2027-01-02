/* test_mfws.c - stand-alone test of the WindowServer GPU back end (mfws).
 *
 *   test_mfws            offline: compile every pipeline variant and encode a
 *                        batch with the offline backend
 *   test_mfws --hw       on the Pi: draw through mfws into the tool's own BOs
 *                        and compare every pixel with a CPU reference
 *
 * The draws mirror what the stand-in sends: window-pixel vertices, BGRA8
 * raster targets and textures, A8 masks, premultiplied colours, clip rects. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "mfv3d.h"
#include "mfv3d_iokit.h"
#include "mfv3d_offline.h"
#include "mfws.h"

#define W 640
#define H 480
#define TW 64
#define TH 64

static struct mf_device g_dev;   /* only for BO allocation in the test */
static int g_fail;
int pectin_window_failures(void) { return g_fail; }

struct mf_device *
pectin_window_device(void)
{
   return &g_dev;
}

static uint32_t
tex_texel(int x, int y)
{
   /* B = 4x, G = 4y, R = (x^y)*4, A = 255 (opaque, so premultiplication is moot) */
   return 0xff000000u | (uint32_t)(((x ^ y) * 4) & 0xff) << 16 | (uint32_t)((y * 4) & 0xff) << 8 |
          (uint32_t)((x * 4) & 0xff);
}

static uint8_t
mask_texel(int x, int y)
{
   return (uint8_t)((x * 4 + y) & 0xff);
}

static struct mfws_surface
surf(const struct mf_bo *bo, uint32_t w, uint32_t h, uint32_t pitch, uint32_t bpp)
{
   struct mfws_surface s;
   memset(&s, 0, sizeof(s));
   s.handle = bo->handle;
   s.va = bo->offset;
   s.width = w;
   s.height = h;
   s.pitch = pitch;
   s.len = pitch * h;
   s.bpp = bpp;
   return s;
}

/* axis-aligned rectangle [x0,x1) x [y0,y1) as a 4-vertex strip */
static void
rect(struct mfws_vertex v[4], float x0, float y0, float x1, float y1, float u0, float v0, float u1, float v1,
     const float c[4])
{
   const float xs[4] = { x0, x1, x0, x1 }, ys[4] = { y0, y0, y1, y1 };
   const float us[4] = { u0, u1, u0, u1 }, vs[4] = { v0, v0, v1, v1 };
   for (int i = 0; i < 4; i++) {
      v[i] = (struct mfws_vertex){ xs[i], ys[i], us[i], vs[i], us[i], vs[i], c[0], c[1], c[2], c[3] };
   }
}

static uint32_t
pack(float r, float g, float b, float a)
{
   float c[4] = { b, g, r, a };
   uint32_t o = 0;
   for (int i = 0; i < 4; i++) {
      float f = c[i] < 0 ? 0 : c[i] > 1 ? 1 : c[i];
      o |= (uint32_t)lrintf(f * 255.0f) << (8 * i);
   }
   return o;
}

static void
unpack(uint32_t p, float *r, float *g, float *b, float *a)
{
   *b = (p & 0xff) / 255.0f;
   *g = (p >> 8 & 0xff) / 255.0f;
   *r = (p >> 16 & 0xff) / 255.0f;
   *a = (p >> 24) / 255.0f;
}

static int
close_px(uint32_t a, uint32_t b, int tol)
{
   for (int i = 0; i < 4; i++) {
      int d = (int)(a >> (8 * i) & 0xff) - (int)(b >> (8 * i) & 0xff);
      if (d < -tol || d > tol)
         return 0;
   }
   return 1;
}

struct rtex {
   const uint8_t *base;
   int w, h, pitch, fmt, normalized, linear;
   const uint8_t *alpha_base;
   int alpha_pitch;
   const float *ycc;          /* MFWS_FMT_YCC422* / YCC_2P: struct mfws_surface.ycc */
   int c_w, c_h;              /* MFWS_FMT_YCC_2P: chroma plane (Cb Cr pairs at alpha_base / alpha_pitch) */
};

/* Axis-aligned rect, stage texcoords (a0..a1) per stage, pixel-centre sampling. */
struct rdraw {
   int x0, y0, x1, y1;
   float uv[2][4];            /* per stage: u at x0, v at y0, u at x1, v at y1 */
   float col[4];
   int op, in[2];
   const struct rtex *t[2];
   int blend;                 /* 0 none, 1 src-over, 2 state */
   uint8_t bs[6];
   uint8_t wm;
   int texfn;
   float tf[12];
   int vcm_ok;
   float vcm[20], vcm_p[2];
   int bvcm_ok;
   float bvcm[20], bvcm_p[2];
   int unbounded;
   float st[2][12];
   float glass[3];
   int glass_ok;
   float blur_off[16];
   float blur_w[8];
   float blur_edr;
   int blur_taps;
   int blur_div_a;
   int blur_sym;
   float vb[14];
   float vb_edr;
   float hk[28];
   float sdf_k;
};

/* The scalar picture model and GPU encoder share these fixture records. */
float xr10_u8(uint32_t word);
uint32_t u8_to_xr10(float value);
float ref_satf(float value);
void ref_draw(uint32_t *pixels, int pitch, int format, const struct rdraw *picture);
void ref_sample(const struct rtex *tex, float u, float v, float output[4]);
void ref_sdf_image(float u, float v, const float *params, float output[4]);
void ref_vcm(const float *matrix, const float *params, const float *pixel, float weight, float output[4], int clamp);

_Static_assert(sizeof(struct rtex) == 64 && __builtin_offsetof(struct rtex, ycc) == 48, "texture fixture");
_Static_assert(sizeof(struct rdraw) == 752 && __builtin_offsetof(struct rdraw, t) == 80 &&
               __builtin_offsetof(struct rdraw, blur_off) == 460 && __builtin_offsetof(struct rdraw, sdf_k) == 744,
               "draw fixture");
int gpu_rdraw(uint32_t conn, struct mfws_surface dst, const struct rdraw *r, const struct mfws_surface *ts);

static int
compare_region(const char *name, const uint32_t *fb, const uint32_t *ref, int pitch_px, int x0, int y0, int x1,
               int y1, int tol)
{
   int n = 0, rb = 0;
   uint32_t g0 = 0, w0 = 0;
   int fx = 0, fy = 0;
   for (int y = y0; y < y1; y++)
      for (int x = x0; x < x1; x++) {
         n++;
         if (!close_px(fb[y * pitch_px + x], ref[y * pitch_px + x], tol)) {
            if (!rb) { g0 = fb[y * pitch_px + x]; w0 = ref[y * pitch_px + x]; fx = x; fy = y; }
            rb++;
         }
      }
   printf("  %-22s %5d of %5d wrong", name, rb, n);
   if (rb)
      printf(" (first (%d,%d): got 0x%08x want 0x%08x)", fx, fy, g0, w0);
   printf("\n");
   return rb;
}

static void
ref_cs_get_bgra(const uint32_t *px, int sw, int sh, int x, int y, float o[4])
{
   o[0] = o[1] = o[2] = o[3] = 0.0f;
   if (x < 0 || y < 0 || x >= sw || y >= sh)
      return;
   uint32_t p = px[y * sw + x];
   o[0] = (float)((p >> 16) & 255u) / 255.0f;
   o[1] = (float)((p >> 8) & 255u) / 255.0f;
   o[2] = (float)(p & 255u) / 255.0f;
   o[3] = (float)(p >> 24) / 255.0f;
}

static void
ref_cs_bilin_bgra(const uint32_t *px, int sw, int sh, float x, float y, float o[4])
{
   x -= 0.5f; y -= 0.5f;
   int x0 = (int)floorf(x), y0 = (int)floorf(y);
   float fx = x - (float)x0, fy = y - (float)y0;
   float a[4], b[4], c[4], d[4];
   ref_cs_get_bgra(px, sw, sh, x0, y0, a);
   ref_cs_get_bgra(px, sw, sh, x0 + 1, y0, b);
   ref_cs_get_bgra(px, sw, sh, x0, y0 + 1, c);
   ref_cs_get_bgra(px, sw, sh, x0 + 1, y0 + 1, d);
   for (int k = 0; k < 4; k++)
      o[k] = (a[k] * (1.0f - fx) + b[k] * fx) * (1.0f - fy) + (c[k] * (1.0f - fx) + d[k] * fx) * fy;
}

static uint32_t
ref_pack_bgra(const float c[4])
{
   uint32_t r = (uint32_t)(ref_satf(c[0]) * 255.0f + 0.5f);
   uint32_t g = (uint32_t)(ref_satf(c[1]) * 255.0f + 0.5f);
   uint32_t b = (uint32_t)(ref_satf(c[2]) * 255.0f + 0.5f);
   uint32_t a = (uint32_t)(ref_satf(c[3]) * 255.0f + 0.5f);
   return (a << 24) | (r << 16) | (g << 8) | b;
}

int
pectin_window_draws(bool hw, uint32_t conn, struct mf_offline *off, bool *offline_complete)
{
   struct mf_bo *target = mf_bo_create(&g_dev, W * 4 * H, "target");
   struct mf_bo *tex = mf_bo_create(&g_dev, TW * 4 * TH, "tex");
   struct mf_bo *mask = mf_bo_create(&g_dev, TW * TH, "mask");
   if (!target || !tex || !mask) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   uint32_t *tp = tex->map;
   uint8_t *mp = mask->map;
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         tp[y * TW + x] = tex_texel(x, y);
         mp[y * TW + x] = mask_texel(x, y);
      }
   const uint32_t bg = 0xff203040u;
   uint32_t *fb = target->map;
   for (int i = 0; i < W * H; i++)
      fb[i] = bg;
   /* CPU reference */
   uint32_t *ref = malloc(W * H * 4);
   for (int i = 0; i < W * H; i++)
      ref[i] = bg;

   struct mfws_surface dst = surf(target, W, H, W * 4, 4);
   if (getenv("MFWS_PROBE")) {
      /* COLOR draws at several places, optionally one job each */
      const int ox[4] = { 0, 200, 400, 500 }, oy[4] = { 0, 200, 300, 40 };
      for (int k = 0; k < 4; k++) {
         struct mfws_vertex pv[4];
         const float xs[4] = { 0, 64, 0, 64 }, ys[4] = { 0, 0, 64, 64 };
         for (int i = 0; i < 4; i++)
            pv[i] = (struct mfws_vertex){ xs[i] + ox[k], ys[i] + oy[k], 0.125f, 0.25f, 0.375f, 0.5f,
                                          0.625f, 0.75f, 0.875f, 1.0f };
         struct mfws_draw pd;
         memset(&pd, 0, sizeof(pd));
         pd.dst = dst; pd.fs = MFWS_FS_COLOR; pd.blend = k == 3;
         pd.clip_x1 = W; pd.clip_y1 = H;
         pd.verts = pv; pd.count = 4; pd.strip = 1;
         mfws_draw(conn, &pd);
         if (getenv("FLUSH_EACH"))
            mfws_flush();
      }
      mfws_flush();
      for (int k = 0; k < 4; k++) {
         int n = 0;
         for (int y = oy[k]; y < oy[k] + 64; y++)
            for (int x = ox[k]; x < ox[k] + 64; x++)
               n += close_px(fb[y * W + x], 0xffa0bfdfu, 2);
         printf("probe %d at (%d,%d): %d of 4096 drawn, centre 0x%08x\n", k, ox[k], oy[k], n,
                fb[(oy[k] + 32) * W + ox[k] + 32]);
      }
      printf("%s\n", mfws_stats());
      return 0;
   }
   struct mfws_vertex v[4];
   struct mfws_draw d;
   int queued = 0;

   /* 1 COLOR, opaque, replace: red at (16,16)-(116,66) */
   {
      const float c[4] = { 1, 0, 0, 1 };
      rect(v, 16, 16, 116, 66, 0, 0, 0, 0, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_COLOR; d.blend = 0;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 16; y < 66; y++) for (int x = 16; x < 116; x++) ref[y * W + x] = pack(1, 0, 0, 1);
   }
   /* 2 COLOR, premultiplied 50% white, src-over, clipped to x < 180 */
   {
      const float c[4] = { 0.5f, 0.5f, 0.5f, 0.5f };
      rect(v, 100, 40, 220, 100, 0, 0, 0, 0, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_COLOR; d.blend = 1;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = 180; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 40; y < 100; y++)
         for (int x = 100; x < 180; x++) {
            float r, g, b, a;
            unpack(ref[y * W + x], &r, &g, &b, &a);
            ref[y * W + x] = pack(0.5f + r * 0.5f, 0.5f + g * 0.5f, 0.5f + b * 0.5f, 0.5f + a * 0.5f);
         }
   }
   /* 3 TEX, nearest, texel coordinates, 1:1 at (300,20) */
   {
      const float c[4] = { 1, 1, 1, 1 };
      rect(v, 300, 20, 300 + TW, 20 + TH, 0, 0, TW, TH, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_TEX; d.blend = 1;
      d.tex[0] = surf(tex, TW, TH, TW * 4, 4); d.tex[0].normalized = 0; d.tex[0].linear = 0;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 0; y < TH; y++) for (int x = 0; x < TW; x++) ref[(20 + y) * W + 300 + x] = tex_texel(x, y);
   }
   /* 4 TEX, normalized coordinates, linear, 1:1 texel-centred (exact) at (400,20), tinted 50% */
   {
      const float c[4] = { 0.5f, 0.5f, 0.5f, 0.5f };
      rect(v, 400, 20, 400 + TW, 20 + TH, 0, 0, 1, 1, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_TEX; d.blend = 0;
      d.tex[0] = surf(tex, TW, TH, TW * 4, 4); d.tex[0].normalized = 1; d.tex[0].linear = 1;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 0; y < TH; y++)
         for (int x = 0; x < TW; x++) {
            float r, g, b, a;
            unpack(tex_texel(x, y), &r, &g, &b, &a);
            ref[(20 + y) * W + 400 + x] = pack(r * 0.5f, g * 0.5f, b * 0.5f, a * 0.5f);
         }
   }
   /* 5 TEX_ALPHA with an A8 texture (glyph style), colour = premultiplied green, src-over, triangle list */
   {
      const float c[4] = { 0, 1, 0, 1 };
      struct mfws_vertex q[6];
      rect(v, 20, 200, 20 + TW, 200 + TH, 0, 0, TW, TH, c);
      q[0] = v[0]; q[1] = v[1]; q[2] = v[2]; q[3] = v[2]; q[4] = v[1]; q[5] = v[3];
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_TEX_ALPHA; d.blend = 1;
      d.tex[0] = surf(mask, TW, TH, TW, 1); d.tex[0].normalized = 0; d.tex[0].linear = 0;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = q; d.count = 6; d.strip = 0;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 0; y < TH; y++)
         for (int x = 0; x < TW; x++) {
            float m = mask_texel(x, y) / 255.0f, r, g, b, a;
            unpack(ref[(200 + y) * W + 20 + x], &r, &g, &b, &a);
            ref[(200 + y) * W + 20 + x] = pack(r * (1 - m), m + g * (1 - m), b * (1 - m), m + a * (1 - m));
         }
   }
   /* 6 TEX_MASK: image * mask.a, src-over */
   {
      const float c[4] = { 1, 1, 1, 1 };
      rect(v, 120, 200, 120 + TW, 200 + TH, 0, 0, 1, 1, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_TEX_MASK; d.blend = 1;
      d.tex[0] = surf(tex, TW, TH, TW * 4, 4); d.tex[0].normalized = 1; d.tex[0].linear = 0;
      d.tex[1] = surf(mask, TW, TH, TW, 1); d.tex[1].normalized = 1; d.tex[1].linear = 0;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 0; y < TH; y++)
         for (int x = 0; x < TW; x++) {
            float m = mask_texel(x, y) / 255.0f, r, g, b, a, tr, tg, tb, ta;
            unpack(tex_texel(x, y), &tr, &tg, &tb, &ta);
            unpack(ref[(200 + y) * W + 120 + x], &r, &g, &b, &a);
            ref[(200 + y) * W + 120 + x] =
               pack(tr * m + r * (1 - m), tg * m + g * (1 - m), tb * m + b * (1 - m), ta * m + a * (1 - m));
         }
   }
   /* 7 SHADOW_ALPHA */
   {
      const float c[4] = { 1, 1, 1, 1 };
      rect(v, 220, 200, 220 + TW, 200 + TH, 0, 0, TW, TH, c);
      memset(&d, 0, sizeof(d));
      d.dst = dst; d.fs = MFWS_FS_SHADOW_ALPHA; d.blend = 1;
      d.tex[0] = surf(mask, TW, TH, TW, 1); d.tex[0].normalized = 0; d.tex[0].linear = 0;
      d.clip_x0 = 0; d.clip_y0 = 0; d.clip_x1 = W; d.clip_y1 = H;
      d.verts = v; d.count = 4; d.strip = 1;
      queued += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
      for (int y = 0; y < TH; y++)
         for (int x = 0; x < TW; x++) {
            float m = mask_texel(x, y) / 255.0f, r, g, b, a;
            unpack(ref[(200 + y) * W + 220 + x], &r, &g, &b, &a);
            ref[(200 + y) * W + 220 + x] = pack(r * (1 - m), g * (1 - m), b * (1 - m), m + a * (1 - m));
         }
   }
   /* ---- stage model (QuartzCore stages, formats, blend state, write mask) ---- */
   struct mf_bo *rgba = mf_bo_create(&g_dev, TW * 4 * TH, "rgba");
   struct mf_bo *rg = mf_bo_create(&g_dev, TW * 2 * TH, "rg");
   struct mf_bo *t2 = mf_bo_create(&g_dev, 64 * 4 * 64, "rgba_target");
   if (!rgba || !rg || !t2) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         uint8_t *p = (uint8_t *)rgba->map + (y * TW + x) * 4;
         p[0] = (uint8_t)(x * 4); p[1] = (uint8_t)(y * 4); p[2] = 128; p[3] = (uint8_t)(255 - x * 2);
         uint8_t *q = (uint8_t *)rg->map + (y * TW + x) * 2;
         q[0] = (uint8_t)(x * 4); q[1] = (uint8_t)(255 - y * 3);
      }
   const struct rtex rt_bgra = { tex->map, TW, TH, TW * 4, MFWS_FMT_BGRA8, 0, 0 };
   const struct rtex rt_rgba = { rgba->map, TW, TH, TW * 4, MFWS_FMT_RGBA8, 0, 0 };
   const struct rtex rt_rg = { rg->map, TW, TH, TW * 2, MFWS_FMT_RG8, 1, 1 };
   const struct rtex rt_r8 = { mask->map, TW, TH, TW, MFWS_FMT_R8, 0, 0 };
   struct mfws_surface s_bgra = surf(tex, TW, TH, TW * 4, 4), s_bgra_n = s_bgra;
   s_bgra_n.normalized = 1;
   struct mfws_surface s_rgba = surf(rgba, TW, TH, TW * 4, 4);
   s_rgba.fmt = MFWS_FMT_RGBA8;
   struct mfws_surface s_rg = surf(rg, TW, TH, TW * 2, 2);
   s_rg.fmt = MFWS_FMT_RG8; s_rg.normalized = 1; s_rg.linear = 1;
   struct mfws_surface s_r8 = surf(mask, TW, TH, TW, 1);
   s_r8.fmt = MFWS_FMT_R8;
   struct stage_case {
      const char *name;
      struct rdraw r;
      struct mfws_surface ts[2];
   } cases[] = {
      { "XRG rgba8", { 20, 300, 84, 364, { { 0, 0, TW, TH }, { 0 } }, { .8f, .8f, .8f, .8f }, MFWS_OP_IMG,
                       { MFWS_IN_XRG, 0 }, { &rt_rgba, NULL }, 1 }, { s_rgba } },
      { "SXR rgba8", { 340, 390, 404, 454, { { 0, 0, TW, TH }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                       { MFWS_IN_SXR, 0 }, { &rt_rgba, NULL }, 0 }, { s_rgba } },
      { "SAR bgra8", { 420, 390, 484, 454, { { 0, 0, TW, TH }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                       { MFWS_IN_SAR, 0 }, { &rt_bgra, NULL }, 0 }, { s_bgra } },
      { "ARA rgba8", { 420, 200, 484, 264, { { 0, 0, TW, TH }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                       { MFWS_IN_ARA, 0 }, { &rt_rgba, NULL }, 0 }, { s_rgba } },
      { "ARX rgba8", { 340, 200, 404, 264, { { 0, 0, TW, TH }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                       { MFWS_IN_ARX, 0 }, { &rt_rgba, NULL }, 0 }, { s_rgba } },
      { "RRRG rg8 linear", { 100, 300, 164, 364, { { 0, 0, 1, 1 }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                             { MFWS_IN_RRRG, 0 }, { &rt_rg, NULL }, 1 }, { s_rg } },
      { "GGGG rg8 linear", { 420, 300, 484, 364, { { 0, 0, 1, 1 }, { 0 } }, { 1, .5f, .25f, 1 }, MFWS_OP_IMG,
                             { MFWS_IN_GGGG, 0 }, { &rt_rg, NULL }, 1 }, { s_rg } },
      { "RRRR r8 replace", { 180, 300, 244, 364, { { 0, 0, TW, TH }, { 0 } }, { 1, .5f, .25f, 1 }, MFWS_OP_IMG,
                             { MFWS_IN_RRRR, 0 }, { &rt_r8, NULL }, 0 }, { s_r8 } },
      { "CIR", { 260, 300, 324, 364, { { -1, -1, 1, 1 }, { 0 } }, { 0, 0, 1, 1 }, MFWS_OP_IMG,
                 { MFWS_IN_CIR, 0 }, { NULL, NULL }, 1 }, { { 0 } } },
      { "SQR", { 340, 300, 404, 364, { { -1.2f, -1.2f, 1.2f, 1.2f }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                 { MFWS_IN_SQR, 0 }, { NULL, NULL }, 1 }, { { 0 } } },
      { "blend dst*src.a", { 20, 390, 84, 454, { { 0 } }, { 0, 0, 0, .5f }, MFWS_OP_COLOR, { 0 }, { NULL },
                             2, { 0, 4, 0, 0, 4, 0 } }, { { 0 } } },
      { "write mask R|A", { 100, 390, 164, 454, { { 0 } }, { .2f, .9f, .4f, 1 }, MFWS_OP_COLOR, { 0 }, { NULL },
                            0, { 0 }, 8 | 1 }, { { 0 } } },
      { "MUA alp/SQR", { 180, 390, 244, 454, { { 0, 0, TW, TH }, { -1.1f, -1.1f, 1.1f, 1.1f } }, { 0, 1, 0, 1 },
                         MFWS_OP_MUA, { MFWS_IN_AAAA, MFWS_IN_SQR }, { &rt_r8, NULL }, 1 }, { s_r8 } },
      { "SHADOW bgra", { 260, 390, 324, 454, { { 0, 0, TW, TH }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_SHADOW,
                         { MFWS_IN_TEX, 0 }, { &rt_bgra, NULL }, 1 }, { s_bgra } },
   };
   const int ncases = (int)(sizeof(cases) / sizeof(cases[0]));
   int squeued = 0;
   for (int i = 0; i < ncases; i++) {
      squeued += gpu_rdraw(conn, dst, &cases[i].r, cases[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(ref, W, 0, &cases[i].r);
   }
   /* RGBA8 target */
   uint32_t *t2p = t2->map;
   uint32_t ref2[64 * 64];
   for (int i = 0; i < 64 * 64; i++)
      t2p[i] = ref2[i] = 0xff402010u; /* R 0x10 G 0x20 B 0x40 in RGBA byte order */
   struct mfws_surface dst2 = surf(t2, 64, 64, 256, 4);
   dst2.fmt = MFWS_FMT_RGBA8;
   const struct rdraw r2a = { 0, 0, 32, 64, { { 0 } }, { 1, 0, 0, 1 }, MFWS_OP_COLOR, { 0 }, { NULL }, 0 };
   const struct rdraw r2b = { 32, 0, 64, 64, { { 0, 0, 32, 64 }, { 0 } }, { 1, 1, 1, 1 }, MFWS_OP_IMG,
                              { MFWS_IN_TEX, 0 }, { &rt_bgra, NULL }, 1 };
   const struct mfws_surface ts2[2] = { s_bgra };
   squeued += gpu_rdraw(conn, dst2, &r2a, ts2);
   squeued += gpu_rdraw(conn, dst2, &r2b, ts2);
   ref_draw(ref2, 64, 1, &r2a);
   ref_draw(ref2, 64, 1, &r2b);

   /* ---- framebuffer fetch, shader blends, texture functions, new inputs and formats ---- */
   struct mf_bo *xrt = mf_bo_create(&g_dev, TW * 4 * TH, "xr10_tex");
   struct mf_bo *f16 = mf_bo_create(&g_dev, TW * 8 * TH, "fp16_tex");
   struct mf_bo *xrd = mf_bo_create(&g_dev, 64 * 4 * 64, "xr10_target");
   struct mf_bo *pbo = mf_bo_create(&g_dev, 4096 + TW * 4 * TH, "parent_buf");
   if (!xrt || !f16 || !xrd || !pbo) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   const uint32_t cpu_pitch = TW * 4 + 32;
   uint8_t *cpu_tex = malloc((size_t)cpu_pitch * TH);
   if (!cpu_tex) {
      printf("FAIL cpu_tex allocation\n");
      return 2;
   }
   for (int y = 0; y < TH; y++) {
      uint32_t *cp = (uint32_t *)(cpu_tex + (size_t)y * cpu_pitch);
      uint32_t *pp = (uint32_t *)((uint8_t *)pbo->map + 4096 + (size_t)y * TW * 4);
      for (int x = 0; x < TW; x++) {
         cp[x] = 0xff000000u | (uint32_t)(((x * 3 + y) & 0xff)) << 16 | (uint32_t)((x * 4) & 0xff) << 8 |
                 (uint32_t)((255 - y * 4) & 0xff);
         pp[x] = tex_texel(TW - 1 - x, y);
      }
   }
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         ((uint32_t *)xrt->map)[y * TW + x] = (uint32_t)(384 + (x * 13) % 520) << 20 |
                                              (uint32_t)(384 + (y * 11) % 520) << 10 | (uint32_t)(300 + (x * y) % 700);
         __fp16 *h = (__fp16 *)((uint8_t *)f16->map + (y * TW + x) * 8);
         h[0] = (__fp16)(x / 40.0f); h[1] = (__fp16)(y / 64.0f); h[2] = (__fp16)(-0.1f + (x + y) / 128.0f);
         h[3] = (__fp16)((x + y) / 126.0f);
      }
   const struct rtex rt_rgba_n = { rgba->map, TW, TH, TW * 4, MFWS_FMT_RGBA8, 1, 0 };
   const struct rtex rt_xr = { xrt->map, TW, TH, TW * 4, MFWS_FMT_XR10, 0, 0 };
   const struct rtex rt_f16 = { f16->map, TW, TH, TW * 8, MFWS_FMT_RGBA16F, 0, 0 };
   const struct rtex rt_cpu = { cpu_tex, TW, TH, (int)cpu_pitch, MFWS_FMT_BGRA8, 1, 1 };
   const struct rtex rt_pbo = { (const uint8_t *)pbo->map + 4096, TW, TH, TW * 4, MFWS_FMT_BGRA8, 0, 0 };
   struct mfws_surface s_rgba_n = s_rgba;
   s_rgba_n.normalized = 1;
   struct mfws_surface s_xr = surf(xrt, TW, TH, TW * 4, 4);
   s_xr.fmt = MFWS_FMT_XR10;
   struct mfws_surface s_f16 = surf(f16, TW, TH, TW * 8, 8);
   s_f16.fmt = MFWS_FMT_RGBA16F;
   struct mfws_surface s_cpu;
   memset(&s_cpu, 0, sizeof(s_cpu));
   s_cpu.width = TW; s_cpu.height = TH; s_cpu.pitch = cpu_pitch; s_cpu.len = cpu_pitch * TH;
   s_cpu.bpp = 4; s_cpu.fmt = MFWS_FMT_BGRA8; s_cpu.normalized = 1; s_cpu.linear = 1; s_cpu.cpu = cpu_tex;
   struct mfws_surface s_pbo = surf(pbo, TW, TH, TW * 4, 4);
   s_pbo.bo_offset = 4096; s_pbo.len = 4096 + TW * 4 * TH;
#define RECT(X, Y, WW, HH) .x0 = (X), .y0 = (Y), .x1 = (X) + (WW), .y1 = (Y) + (HH)
#define VCMM { .8f, .1f, .1f, 0, .1f, .8f, .1f, 0, .1f, .1f, .8f, 0, 0, 0, 0, 1, .05f, .05f, .05f, 0 }
   struct stage_case xc[] = {
      { "bg (rgba replace)", { RECT(300, 110, 320, 128), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                               .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_rgba_n } }, { s_rgba_n } },
      { "PNC sqr/cir", { RECT(300, 110, 64, 64), .uv = { { -1.2f, -1.2f, 1.2f, 1.2f }, { -1, -1, 1, 1 } },
                         .col = { .2f, .1f, 0, .6f }, .op = MFWS_OP_PNC, .in = { MFWS_IN_SQR, MFWS_IN_CIR }, .blend = 1 } },
      { "BDS cir/tex", { RECT(380, 110, 64, 64), .uv = { { -1, -1, 1, 1 }, { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                         .op = MFWS_OP_BDS, .in = { MFWS_IN_CIR, MFWS_IN_TEX }, .t = { NULL, &rt_bgra }, .blend = 1 },
        { { 0 }, s_bgra } },
      { "IMG dst*col", { RECT(460, 110, 64, 64), .col = { .5f, 1, .25f, .75f }, .op = MFWS_OP_IMG,
                         .in = { MFWS_IN_DST }, .blend = 1 } },
      { "VCM sqr", { RECT(540, 110, 64, 64), .uv = { { -1.2f, -1.2f, 1.2f, 1.2f } }, .col = { 1, 1, 1, .9f },
                     .op = MFWS_OP_VCM, .in = { MFWS_IN_SQR }, .blend = 1, .vcm_ok = 1, .vcm = VCMM } },
      { "BVC cir/tex", { RECT(300, 174, 64, 64), .uv = { { -1, -1, 1, 1 }, { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                         .op = MFWS_OP_BVC, .in = { MFWS_IN_CIR, MFWS_IN_TEX }, .t = { NULL, &rt_bgra }, .blend = 1,
                         .vcm_ok = 1, .vcm = VCMM, .vcm_p = { .9f, 1 } },
        { { 0 }, s_bgra } },
      { "plus-darker", { RECT(380, 174, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { .8f, .8f, .8f, .8f },
                         .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = MFWS_BLEND_PLUS_DARKER },
        { s_bgra } },
      { "Bvcm", { RECT(460, 174, 64, 64), .col = { .5f, .5f, .5f, .5f }, .op = MFWS_OP_COLOR,
                  .blend = MFWS_BLEND_VCM, .bvcm_ok = 1, .bvcm = VCMM, .bvcm_p = { .8f, 0 } } },
      { "blend max/min", { RECT(540, 174, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                           .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = 2,
                           .bs = { 1, 1, 4, 1, 1, 3 } },
        { s_bgra } },
      { "LUMC", { RECT(480, 20, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, .7f }, .op = MFWS_OP_IMG,
                  .in = { MFWS_IN_TEX }, .t = { &rt_rgba }, .blend = 1, .texfn = MFWS_TF_LUMC,
                  .tf = { .5f, -.2f, .6f, .05f } },
        { s_rgba } },
      { "CM3", { RECT(560, 20, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, .8f }, .op = MFWS_OP_IMG,
                 .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = 1, .texfn = MFWS_TF_CM3,
                 .tf = { .5f, .2f, .1f, .2f, .6f, .1f, .1f, .1f, .7f, .05f, 0, .02f } },
        { s_bgra } },
      { "MIX tex/dst", { RECT(340, 390, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                         .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX, MFWS_IN_DST }, .t = { &rt_bgra }, .blend = 1,
                         .texfn = MFWS_TF_MIX, .tf = { .25f, .5f, .75f, .5f } },
        { s_bgra } },
      { "SDRN", { RECT(420, 390, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                  .in = { MFWS_IN_TEX }, .t = { &rt_rgba }, .blend = 1, .texfn = MFWS_TF_SDRN, .tf = { .6f, 1 } },
        { s_rgba } },
      { "GLASS", { RECT(500, 390, 64, 64), .uv = { { -40, -40, 40, 40 } }, .col = { 1, 1, 1, 1 },
                   .op = MFWS_OP_GLASS, .blend = 1, .glass = { 30, 25, 8 }, .glass_ok = 1 } },
      { "RRG", { RECT(570, 390, 64, 64), .uv = { { -1.5f, -1.5f, 1.5f, 1.5f } }, .col = { 0, 0, 0, .8f },
                 .op = MFWS_OP_IMG, .in = { MFWS_IN_RRG }, .blend = 1,
                 .st = { { .1f, -.2f, .3f, -.1f, .05f, 1.2f, .3f } } } },
      { "MUA wht/RSD", { RECT(300, 240, 64, 48), .uv = { { 0, 0, 1, 1 }, { -1.2f, -1.2f, 1.2f, 1.2f } },
                         .col = { 1, .5f, 0, 1 }, .op = MFWS_OP_MUA, .in = { MFWS_IN_WHT, MFWS_IN_RSD }, .blend = 1,
                         .st = { { 0 }, { .8f, .5f } } } },
      { "fp16 tex", { RECT(380, 240, 64, 48), .uv = { { 0, 0, TW, 48 } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                      .in = { MFWS_IN_TEX }, .t = { &rt_f16 } },
        { s_f16 } },
      { "XR10 tex", { RECT(460, 240, 64, 48), .uv = { { 0, 0, TW, 48 } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                      .in = { MFWS_IN_XRG }, .t = { &rt_xr } },
        { s_xr } },
      { "GAIN", { RECT(20, 120, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                  .in = { MFWS_IN_TEX }, .t = { &rt_rgba }, .blend = 1, .texfn = MFWS_TF_GAIN, .tf = { 1.4f } },
        { s_rgba } },
      { "CMA", { RECT(100, 120, 64, 64), .col = { .8f, .4f, .2f, .5f }, .op = MFWS_OP_IMG,
                 .blend = 1, .texfn = MFWS_TF_CMA } },
      { "staged cpu tex", { RECT(180, 120, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                            .in = { MFWS_IN_TEX }, .t = { &rt_cpu }, .blend = 0 },
        { s_cpu } },
      { "bo_offset tex", { RECT(540, 240, 64, 48), .uv = { { 0, 0, TW, 48 } }, .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                           .in = { MFWS_IN_TEX }, .t = { &rt_pbo }, .blend = 0 },
        { s_pbo } },
   };
   const int nxc = (int)(sizeof(xc) / sizeof(xc[0]));
   for (int i = 0; i < nxc; i++) {
      squeued += gpu_rdraw(conn, dst, &xc[i].r, xc[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(ref, W, 0, &xc[i].r);
   }
   /* BGR10_XR target (R32UI render target, everything blended in the shader) */
   uint32_t *xrp = xrd->map;
   uint32_t refx[64 * 64];
   for (int y = 0; y < 64; y++)
      for (int x = 0; x < 64; x++)
         xrp[y * 64 + x] = refx[y * 64 + x] = (uint32_t)(384 + (x * 16) % 511) << 20 | (uint32_t)(384 + y * 8) << 10 |
                                              (uint32_t)(200 + x * 10);
   struct mfws_surface dstx = surf(xrd, 64, 64, 256, 4);
   dstx.fmt = MFWS_FMT_XR10;
   struct stage_case xx[] = {
      { "xr10 colour sover", { RECT(0, 0, 32, 32), .col = { .2f, .4f, .6f, .5f }, .op = MFWS_OP_COLOR, .blend = 1 } },
      { "xr10 tex state", { RECT(32, 0, 32, 32), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                            .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_rgba }, .blend = 2,
                            .bs = { 4, 5, 0, 1, 5, 0 } },
        { s_rgba } },
      { "xr10 wmask R|B", { RECT(0, 32, 32, 32), .col = { 1, 0, .5f, 1 }, .op = MFWS_OP_COLOR, .wm = 8 | 2 } },
      { "xr10 plus-darker", { RECT(32, 32, 32, 32), .uv = { { 0, 0, TW, TH } }, .col = { .9f, .9f, .9f, .9f },
                              .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra },
                              .blend = MFWS_BLEND_PLUS_DARKER },
        { s_bgra } },
   };
   const int nxx = (int)(sizeof(xx) / sizeof(xx[0]));
   for (int i = 0; i < nxx; i++) {
      squeued += gpu_rdraw(conn, dstx, &xx[i].r, xx[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(refx, 64, 2, &xx[i].r);
   }
   /* Wave-2 ops: LRP, ADD, SPL, S1A, CM3NB, Bcdg, GGGG/INV/AAA1, BLUR (BGRA8 + RGBA16F_RAW) */
   enum { wave_height = 96 + 64 }; // matrix+bias covers y in [96,160)
   struct mf_bo *t3 = mf_bo_create(&g_dev, 256 * 4 * wave_height, "wave2_target");
   if (!t3) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   uint32_t *t3p = t3->map;
   uint32_t ref3[256 * wave_height];
   for (int i = 0; i < 256 * wave_height; i++)
      t3p[i] = ref3[i] = 0xff304860u;
   struct mfws_surface dst3 = surf(t3, 256, wave_height, 256 * 4, 4);
   const struct rtex rt_f16_raw = { f16->map, TW, TH, TW * 8, MFWS_FMT_RGBA16F_RAW, 1, 1 };
   struct mfws_surface s_f16_raw = s_f16;
   s_f16_raw.fmt = MFWS_FMT_RGBA16F_RAW; s_f16_raw.normalized = 1; s_f16_raw.linear = 1;
   const struct rtex rt_bgra_lin = { tex->map, TW, TH, TW * 4, MFWS_FMT_BGRA8, 1, 1 };
   struct mfws_surface s_bgra_lin = s_bgra_n; s_bgra_lin.linear = 1;
   struct stage_case w2[] = {
      { "LRP rgba/bgra", { RECT(0, 0, 64, 64), .uv = { { 0, 0, TW, TH }, { 0, 0, TW, TH } },
                           .col = { 1, 1, 1, .4f }, .op = MFWS_OP_LRP, .in = { MFWS_IN_TEX, MFWS_IN_TEX },
                           .t = { &rt_rgba, &rt_bgra }, .blend = 0 }, { s_rgba, s_bgra } },
      { "ADD gggg/inv", { RECT(64, 0, 64, 64), .uv = { { 0, 0, TW, TH }, { 0, 0, TW, TH } },
                          .col = { 1, 1, 1, 1 }, .op = MFWS_OP_ADD, .in = { MFWS_IN_GGGG, MFWS_IN_INV },
                          .t = { &rt_rgba, &rt_bgra }, .blend = 0 }, { s_rgba, s_bgra } },
      { "SPL cir", { RECT(128, 0, 64, 64), .uv = { { -1, -1, 1, 1 } }, .col = { .2f, .8f, .4f, .9f },
                     .op = MFWS_OP_SPL, .in = { MFWS_IN_CIR }, .blend = 1 } },
      { "S1A sqr", { RECT(192, 0, 64, 64), .uv = { { -1.2f, -1.2f, 1.2f, 1.2f } }, .col = { .9f, .3f, .1f, .7f },
                     .op = MFWS_OP_S1A, .in = { MFWS_IN_SQR }, .blend = 1 } },
      { "CM3NB aaa1", { RECT(0, 64, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                        .op = MFWS_OP_IMG, .in = { MFWS_IN_AAA1 }, .t = { &rt_rgba }, .blend = 0,
                        .texfn = MFWS_TF_CM3NB, .tf = { .7f, .1f, .2f, .1f, .8f, .1f, .2f, .1f, .6f } },
        { s_rgba } },
      { "Bcdg", { RECT(64, 64, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { .7f, .7f, .7f, .7f },
                  .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_rgba }, .blend = MFWS_BLEND_CDG },
        { s_rgba } },
      { "BLUR 4-tap bgra", { RECT(128, 64, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                             .op = MFWS_OP_BLUR, .in = { MFWS_IN_TEX }, .t = { &rt_bgra_lin }, .blend = 0,
                             .blur_off = { -.02f, -.02f, .02f, -.02f, -.02f, .02f, .02f, .02f },
                             .blur_w = { .25f, .25f, .25f, .25f }, .blur_edr = 1.0f, .blur_taps = 4, .blur_div_a = 1 },
        { s_bgra_lin } },
      { "BLUR 6-tap f16", { RECT(192, 64, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                            .op = MFWS_OP_BLUR, .in = { MFWS_IN_TEX }, .t = { &rt_f16_raw }, .blend = 0,
                            .blur_off = { -.03f, 0, .03f, 0, 0, -.03f, 0, .03f, -.02f, -.02f, .02f, .02f },
                            .blur_w = { .2f, .2f, .15f, .15f, .15f, .15f }, .blur_edr = 0.9f, .blur_taps = 6 },
        { s_f16_raw } },
      { "BLUR ds8 (16 taps, 4 signs)", { RECT(96, 48, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                                         .op = MFWS_OP_BLUR, .in = { MFWS_IN_TEX }, .t = { &rt_bgra_lin }, .blend = 0,
                                         .blur_off = { .01f, .02f, .03f, .01f, .02f, .04f, .05f, .03f },
                                         .blur_w = { .0625f, .0625f, .0625f, .0625f }, .blur_edr = 1.0f,
                                         .blur_taps = 4, .blur_sym = 2 },
        { s_bgra_lin } },
      { "BLUR dsb2 (centre + 3 pairs)", { RECT(32, 32, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                                          .op = MFWS_OP_BLUR, .in = { MFWS_IN_TEX }, .t = { &rt_f16_raw }, .blend = 0,
                                          .blur_off = { 0, 0, .02f, 0, 0, .02f, .03f, .03f },
                                          .blur_w = { .1f, .15f, .15f, .1f }, .blur_edr = 1.0f, .blur_taps = 4,
                                          .blur_sym = 1 },
        { s_f16_raw } },
      { "RGBA matrix + bias", { RECT(32, 96, 64, 64), .uv = { {0, 0, 1, 1} }, .col = { .5f, .25f, 1, .5f },
                               .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .texfn = MFWS_TF_CM4,
                               .hk = {0,0,1,0, 0,0,0,1, 0,1,0,0, 1,0,0,0, -.5f,.25f,.5f,.75f} }, { s_bgra } },
      { "Badc colour", { RECT(96, 32, 64, 64), .col = { .15f, .9f, .3f, .6f }, .op = MFWS_OP_IMG,
                         .in = { MFWS_IN_WHT }, .blend = MFWS_BLEND_ADC } },
      { "Bdrk colour", { RECT(160, 32, 64, 64), .col = { .3f, .5f, .1f, .6f }, .op = MFWS_OP_IMG,
                         .in = { MFWS_IN_WHT }, .blend = MFWS_BLEND_DRK } },
   };
   const int nw2 = (int)(sizeof(w2) / sizeof(w2[0]));
   for (int i = 0; i < nw2; i++) {
      squeued += gpu_rdraw(conn, dst3, &w2[i].r, w2[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(ref3, 256, 0, &w2[i].r);
   }

   /* RGBA16F target (64x64, 8 bpp): replace, src-over (TLB read with linear->sRGB), plus-darker */
   struct mf_bo *f16d = mf_bo_create(&g_dev, 64 * 8 * 64, "f16_target");
   if (!f16d) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   __fp16 *f16p = f16d->map;
   __fp16 reff[64 * 64 * 4];
   for (int y = 0; y < 64; y++)
      for (int x = 0; x < 64; x++) {
         __fp16 *p = &f16p[(y * 64 + x) * 4];
         __fp16 *q = &reff[(y * 64 + x) * 4];
         p[0] = q[0] = (__fp16)(x / 63.0f * 0.5f);
         p[1] = q[1] = (__fp16)(y / 63.0f * 0.5f);
         p[2] = q[2] = (__fp16)0.25f;
         p[3] = q[3] = (__fp16)1.0f;
      }
   struct mfws_surface dstf = surf(f16d, 64, 64, 64 * 8, 8);
   dstf.fmt = MFWS_FMT_RGBA16F;
   struct stage_case xf[] = {
      { "f16 replace", { RECT(0, 0, 32, 32), .col = { .2f, .4f, .8f, 1.0f }, .op = MFWS_OP_COLOR, .blend = 0 } },
      { "f16 sover", { RECT(32, 0, 32, 32), .col = { .5f, .25f, .1f, .5f }, .op = MFWS_OP_COLOR, .blend = 1 } },
      { "f16 tex replace", { RECT(0, 32, 32, 32), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                             .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = 0 }, { s_bgra } },
      { "f16 plus-darker", { RECT(32, 32, 32, 32), .col = { .6f, .5f, .4f, .8f }, .op = MFWS_OP_COLOR,
                             .blend = MFWS_BLEND_PLUS_DARKER } },
   };
   const int nxf = (int)(sizeof(xf) / sizeof(xf[0]));
   for (int i = 0; i < nxf; i++) {
      squeued += gpu_rdraw(conn, dstf, &xf[i].r, xf[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      /* CPU reference on RGBA16F target: straight clamped sRGB [0,1] (no lin_to_srgb8), blend, write float */
      uint32_t tmp[64 * 64];
      for (int p = 0; p < 64 * 64; p++) {
         const __fp16 *h = &reff[p * 4];
         uint32_t ch[4];
         for (int k = 0; k < 4; k++) {
            float v = (float)h[k];
            ch[k] = v <= 0.0f ? 0u : v >= 1.0f ? 255u : (uint32_t)(v * 255.0f + 0.5f);
         }
         tmp[p] = (ch[3] << 24) | (ch[0] << 16) | (ch[1] << 8) | ch[2];
      }
      ref_draw(tmp, 64, 0, &xf[i].r);
      for (int y = xf[i].r.y0; y < xf[i].r.y1; y++)
         for (int x = xf[i].r.x0; x < xf[i].r.x1; x++) {
            uint32_t px = tmp[y * 64 + x];
            __fp16 *h = &reff[(y * 64 + x) * 4];
            h[0] = (__fp16)(((px >> 16) & 0xff) / 255.0f);
            h[1] = (__fp16)(((px >> 8) & 0xff) / 255.0f);
            h[2] = (__fp16)((px & 0xff) / 255.0f);
            h[3] = (__fp16)((px >> 24) / 255.0f);
         }
   }

   /* Unbounded-range RGBA16F ("Xhfcu") in-shader vibrant_color_matrix_sover: RGB leaves [0, 1] (bias +0.6 and
    * -0.9, P0 <= 0 = no clamp), only alpha is saturated; reference computed in float */
   {
      static const float UM[20] = { 1.1f, 0, 0, 0,  0, 1.0f, 0, 0,  0, 0, 1.2f, 0,  0, 0, 0, 1,  0.6f, -0.9f, 0.3f, 0 };
      struct rdraw ru = { RECT(16, 16, 32, 32), .col = { 1, 1, 1, .75f }, .op = MFWS_OP_COLOR,
                          .blend = MFWS_BLEND_VCM, .bvcm_ok = 1, .bvcm = { 0 }, .bvcm_p = { 0, 0 }, .unbounded = 1 };
      memcpy(ru.bvcm, UM, sizeof(UM));
      struct mfws_surface no_t[2];
      memset(no_t, 0, sizeof(no_t));
      squeued += gpu_rdraw(conn, dstf, &ru, no_t);
      for (int y = ru.y0; y < ru.y1; y++)
         for (int x = ru.x0; x < ru.x1; x++) {
            __fp16 *h = &reff[(y * 64 + x) * 4];
            float d[4] = { h[0], h[1], h[2], h[3] }, v[4];
            ref_vcm(UM, ru.bvcm_p, d, ru.col[3], v, 0);
            for (int k = 0; k < 3; k++) h[k] = (__fp16)(v[k] + d[k] * (1.0f - v[3]));
            h[3] = (__fp16)ref_satf(v[3] + d[3] * (1.0f - v[3]));
         }
   }

   /* Wave 3 target (256x192 BGRA8): XR10_2P (BO + staged), XR10_1P, RGBA16U, VBLUR, chained DST, big_cache */
   struct mf_bo *t4 = mf_bo_create(&g_dev, 256 * 4 * 192, "wave3_target");
   struct mf_bo *xr2p_bo = mf_bo_create(&g_dev, TW * 4 * TH + TW * TH + 64, "xr10_2p");
   if (!t4 || !xr2p_bo) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   uint32_t *t4p = t4->map;
   uint32_t *ref4 = malloc(256 * 192 * 4);
   for (int i = 0; i < 256 * 192; i++)
      t4p[i] = ref4[i] = 0xff304050u;
   /* 2-plane RGB10A8_2P_XR10 in one BO: plane 0 at 0, plane 1 at TW*4*TH */
   uint32_t *xr2p_c = xr2p_bo->map;
   uint8_t *xr2p_a = (uint8_t *)xr2p_bo->map + TW * 4 * TH;
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         uint32_t r = u8_to_xr10(x / 63.0f), g = u8_to_xr10(y / 63.0f), bb = u8_to_xr10(((x ^ y) & 63) / 63.0f);
         xr2p_c[y * TW + x] = (r << 20) | (g << 10) | bb;
         xr2p_a[y * TW + x] = ((x + y) % 7 == 0) ? 0u : (uint8_t)(40 + ((x * 3 + y * 2) & 215));
      }
   /* 1-plane XR10_1P with zero words & dark (<4) pixels */
   uint32_t xr1p_cpu[TW * TH];
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         if ((x + y) % 5 == 0) xr1p_cpu[y * TW + x] = 0u;
         else if ((x + y) % 5 == 1) xr1p_cpu[y * TW + x] = (386u << 20) | (386u << 10) | 386u; /* r,g,b=1 < 4 -> 0 */
         else xr1p_cpu[y * TW + x] = (u8_to_xr10(x / 63.0f) << 20) | (u8_to_xr10(y / 63.0f) << 10) | u8_to_xr10(0.6f);
      }
   /* RGBA16Unorm (pf=110, 8 bpp) */
   uint16_t u16_cpu[TW * TH * 4];
   for (int y = 0; y < TH; y++)
      for (int x = 0; x < TW; x++) {
         uint16_t *q = &u16_cpu[(y * TW + x) * 4];
         q[0] = (uint16_t)((x * 4) << 8 | 0x7fu);
         q[1] = (uint16_t)((y * 4) << 8 | 0x33u);
         q[2] = (uint16_t)((((x + y) * 2) & 255) << 8);
         q[3] = (uint16_t)(0xc800u | 0x55u);
      }
   /* Summed-area table (65x65 RGBA32F) of tex[] for VBLUR */
   float *sat_cpu = calloc((size_t)(TW + 1) * (size_t)(TH + 1) * 4u, sizeof(float));
   for (int y = 0; y < TH; y++) {
      float run[4] = { 0, 0, 0, 0 };
      for (int x = 0; x < TW; x++) {
         uint32_t px = tp[y * TW + x];
         float c[4] = { ((px >> 16) & 255) / 255.0f, ((px >> 8) & 255) / 255.0f, (px & 255) / 255.0f,
                        (px >> 24) / 255.0f };
         float *o = sat_cpu + ((size_t)(y + 1) * (TW + 1) + (size_t)(x + 1)) * 4;
         const float *up = sat_cpu + ((size_t)y * (TW + 1) + (size_t)(x + 1)) * 4;
         for (int ch = 0; ch < 4; ch++) { run[ch] += c[ch]; o[ch] = up[ch] + run[ch]; }
      }
   }
   struct mfws_surface s_xr2p_bo = surf(xr2p_bo, TW, TH, TW * 4, 4);
   s_xr2p_bo.len = TW * 4 * TH + TW * TH + 64;
   s_xr2p_bo.fmt = MFWS_FMT_XR10_2P;
   s_xr2p_bo.alpha_off = TW * 4 * TH;
   s_xr2p_bo.alpha_pitch = TW;
   struct mfws_surface s_xr2p_cpu = { .width = TW, .height = TH, .pitch = TW * 4, .len = TW * 4 * TH, .bpp = 4,
                                      .fmt = MFWS_FMT_XR10_2P, .linear = 1, .cpu = xr2p_c,
                                      .alpha_cpu = xr2p_a, .alpha_pitch = TW };
   struct mfws_surface s_xr1p = { .width = TW, .height = TH, .pitch = TW * 4, .len = TW * 4 * TH, .bpp = 4,
                                  .fmt = MFWS_FMT_XR10_1P, .cpu = xr1p_cpu };
   struct mfws_surface s_u16 = { .width = TW, .height = TH, .pitch = TW * 8, .len = TW * 8 * TH, .bpp = 8,
                                 .fmt = MFWS_FMT_RGBA16U, .cpu = u16_cpu };
   struct mfws_surface s_sat = { .width = TW + 1, .height = TH + 1, .pitch = (TW + 1) * 16,
                                 .len = (TW + 1) * (TH + 1) * 16, .bpp = 16, .fmt = MFWS_FMT_RGBA32F,
                                 .normalized = 1, .cpu = sat_cpu };
   struct mfws_surface s_m8n = s_r8;
   s_m8n.normalized = 1;
   struct mfws_surface s_bgran = s_bgra;
   s_bgran.normalized = 1;
   const struct rtex rt_xr2p = { (const uint8_t *)xr2p_c, TW, TH, TW * 4, MFWS_FMT_XR10_2P, 0, 0, xr2p_a, TW };
   const struct rtex rt_xr2p_lin = { (const uint8_t *)xr2p_c, TW, TH, TW * 4, MFWS_FMT_XR10_2P, 0, 1, xr2p_a, TW };
   const struct rtex rt_xr1p = { (const uint8_t *)xr1p_cpu, TW, TH, TW * 4, MFWS_FMT_XR10_1P, 0, 0, NULL, 0 };
   const struct rtex rt_u16 = { (const uint8_t *)u16_cpu, TW, TH, TW * 8, MFWS_FMT_RGBA16U, 0, 0, NULL, 0 };
   const struct rtex rt_sat = { (const uint8_t *)sat_cpu, TW + 1, TH + 1, (TW + 1) * 16, MFWS_FMT_RGBA32F, 1, 0, NULL, 0 };
   const struct rtex rt_m8n = { mp, TW, TH, TW, MFWS_FMT_R8, 1, 0, NULL, 0 };
   const struct rtex rt_bgran = { (const uint8_t *)tp, TW, TH, TW * 4, MFWS_FMT_BGRA8, 1, 0, NULL, 0 };
   struct mfws_surface dst4 = surf(t4, 256, 192, 256 * 4, 4);
   struct stage_case w3[] = {
      { "xr10_2p bo", { RECT(0, 0, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                        .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_xr2p }, .blend = 1 }, { s_xr2p_bo } },
      { "xr10_2p staged", { RECT(64, 0, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                            .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_xr2p_lin }, .blend = 1 },
        { s_xr2p_cpu } },
      { "xr10_1p", { RECT(128, 0, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                     .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_xr1p }, .blend = 1 }, { s_xr1p } },
      { "rgba16u", { RECT(192, 0, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                     .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_u16 }, .blend = 1 }, { s_u16 } },
      { "vblur basic", { RECT(0, 64, 64, 64), .uv = { { 0, 0, 1, 1 }, { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                         .op = MFWS_OP_VBLUR, .in = { MFWS_IN_TEX, MFWS_IN_TEX }, .t = { &rt_sat, &rt_m8n },
                         .vb = { 6.0f, 0, 0, 0, 0, 0, 0, 1.0f, 0, 0, 0, 0, 0, 0 }, .vb_edr = 1.0f, .blend = 0 },
        { s_sat, s_m8n } },
      { "vblur div2+fill", { RECT(64, 64, 64, 64), .uv = { { 0, 0, 1, 1 }, { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                             .op = MFWS_OP_VBLUR, .in = { MFWS_IN_TEX, MFWS_IN_TEX }, .t = { &rt_sat, &rt_bgran },
                             .vb = { 5.137f, 0, 2.0f, 0.05f, 0, 0, 0.1f, 0.7f, 4.23f, 0.3f, 0.2f, 0.25f, 0, 0 },
                             .vb_edr = 0.9f, .blend = 0 },
        { s_sat, s_bgran } },
      /* chained same-batch in0=DST (LUMC -> CM3 -> GAIN -> SDRN) */
      { "chain dst seed", { RECT(128, 64, 64, 64), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                            .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = 0 }, { s_bgra } },
      { "chain dst lumc", { RECT(128, 64, 64, 64), .col = { 1, 1, 1, 0.6f }, .op = MFWS_OP_IMG,
                            .in = { MFWS_IN_DST }, .texfn = MFWS_TF_LUMC, .tf = { 0.1f, -0.2f, 0.9f, 0.05f },
                            .blend = 0 } },
      { "chain dst gain", { RECT(128, 64, 64, 64), .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                            .in = { MFWS_IN_DST }, .texfn = MFWS_TF_GAIN, .tf = { 0.85f }, .blend = 0 } },
      { "chain dst sdrn", { RECT(128, 64, 64, 64), .col = { 1, 1, 1, 1 }, .op = MFWS_OP_IMG,
                            .in = { MFWS_IN_DST }, .texfn = MFWS_TF_SDRN, .tf = { 0.8f, 1.0f }, .blend = 0 } },
   };
   const int nw3 = (int)(sizeof(w3) / sizeof(w3[0]));
   for (int i = 0; i < nw3; i++) {
      squeued += gpu_rdraw(conn, dst4, &w3[i].r, w3[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(ref4, 256, 0, &w3[i].r);
   }
   /* big_cache (> 10 MiB CPU-only texture): upload once, flush, hit cache on 2nd batch, then mutate & re-upload */
   const uint32_t BW = 2048, BH = 1408; /* 11.53 MiB > UPLOAD_LG_SIZE */
   uint32_t *big_cpu = malloc((size_t)BW * BH * 4);
   for (uint32_t y = 0; y < BH; y++)
      for (uint32_t x = 0; x < BW; x++)
         big_cpu[y * BW + x] = 0xff000000u | (((x >> 3) & 255u) << 16) | (((y >> 3) & 255u) << 8) |
                               (((x + y) >> 4) & 255u);
   struct mfws_surface s_big = { .width = BW, .height = BH, .pitch = BW * 4, .len = BW * BH * 4, .bpp = 4,
                                 .fmt = MFWS_FMT_BGRA8, .normalized = 1, .linear = 1, .cpu = big_cpu };
   const struct rtex rt_big = { (const uint8_t *)big_cpu, (int)BW, (int)BH, (int)(BW * 4), MFWS_FMT_BGRA8, 1, 1,
                                NULL, 0 };
   struct stage_case big_c[3] = {
      { "big_cache upload", { RECT(0, 128, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                              .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_big }, .blend = 0 }, { s_big } },
      { "big_cache hit", { RECT(64, 128, 64, 64), .uv = { { 0.25f, 0.25f, 0.75f, 0.75f } }, .col = { 1, 1, 1, 1 },
                           .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_big }, .blend = 0 }, { s_big } },
      { "big_cache mutate", { RECT(128, 128, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                              .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_big }, .blend = 0 }, { s_big } },
   };
   squeued += gpu_rdraw(conn, dst4, &big_c[0].r, big_c[0].ts);
   ref_draw(ref4, 256, 0, &big_c[0].r);
   mfws_flush(); /* force 2nd draw into a new batch to test cross-batch big_cache hit */
   squeued += gpu_rdraw(conn, dst4, &big_c[1].r, big_c[1].ts);
   ref_draw(ref4, 256, 0, &big_c[1].r);
   // Change a small region between the old sparse fingerprint samples.
   // The preceding draw must retain its snapshot until submitted.
   const unsigned before_edit = hw ? 0 : off->cl_count;
   for (unsigned y = 704; y < 726; ++y)
      for (unsigned x = 1024; x < 1056; ++x)
         big_cpu[y * BW + x] ^= 0x00402010u;
   squeued += gpu_rdraw(conn, dst4, &big_c[2].r, big_c[2].ts);
   ref_draw(ref4, 256, 0, &big_c[2].r);
   if (!hw) {
      bool current = false;
      for (unsigned i = 0; i < off->bo_count; ++i) {
         const struct mf_bo *bo = off->bos[i];
         if (bo && !strcmp(bo->name, "mfws_big_cache") && bo->map && bo->size >= s_big.len)
            current = !memcmp(bo->map, big_cpu, s_big.len);
      }
      if (!current || off->cl_count != before_edit + 1) {
         printf("FAIL sparse texture edit (snapshot %d prior submissions %u)\n", current, off->cl_count - before_edit);
         g_fail++;
      }
   }

   /* 2-plane RGB10A8_2P_XR10 MRT target (64x64: RT0=R32_UINT plane 0, RT1=R8_UINT plane 1) */
   struct mf_bo *xr2d = mf_bo_create(&g_dev, 64 * 4 * 64 + 64 * 64 + 64, "xr10_2p_dst");
   if (!xr2d) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   uint32_t *xr2_c = xr2d->map;
   uint8_t *xr2_a = (uint8_t *)xr2d->map + 64 * 4 * 64;
   uint32_t ref_xr2_bgra[64 * 64];
   for (int y = 0; y < 64; y++)
      for (int x = 0; x < 64; x++) {
         uint8_t a8 = ((x + y) & 15) == 0 ? 0u : 180u;
         if (!a8) {
            xr2_c[y * 64 + x] = (384u << 20) | (384u << 10) | 384u;
            xr2_a[y * 64 + x] = 0u;
            ref_xr2_bgra[y * 64 + x] = 0u;
         } else {
            uint32_t r8 = (uint32_t)(x * 4), g8 = (uint32_t)(y * 4), b8 = 100u;
            xr2_c[y * 64 + x] = (u8_to_xr10(r8 / 255.0f) << 20) | (u8_to_xr10(g8 / 255.0f) << 10) |
                                u8_to_xr10(b8 / 255.0f);
            xr2_a[y * 64 + x] = a8;
            ref_xr2_bgra[y * 64 + x] = ((uint32_t)a8 << 24) | (r8 << 16) | (g8 << 8) | b8;
         }
      }
   struct mfws_surface dst_xr2 = surf(xr2d, 64, 64, 64 * 4, 4);
   dst_xr2.len = 64 * 4 * 64 + 64 * 64 + 64;
   dst_xr2.fmt = MFWS_FMT_XR10_2P;
   dst_xr2.alpha_off = 64 * 4 * 64;
   dst_xr2.alpha_pitch = 64;
   struct stage_case x2[] = {
      { "xr2p dst replace", { RECT(0, 0, 32, 32), .col = { .6f, .3f, .2f, .8f }, .op = MFWS_OP_COLOR, .blend = 0 } },
      { "xr2p dst zero a", { RECT(32, 0, 32, 32), .col = { .5f, .5f, .5f, 0.0f }, .op = MFWS_OP_COLOR, .blend = 0 } },
      { "xr2p dst sover", { RECT(0, 32, 32, 32), .col = { .4f, .2f, .5f, .5f }, .op = MFWS_OP_COLOR, .blend = 1 } },
      { "xr2p dst tex wm", { RECT(32, 32, 32, 32), .uv = { { 0, 0, TW, TH } }, .col = { 1, 1, 1, 1 },
                             .op = MFWS_OP_IMG, .in = { MFWS_IN_TEX }, .t = { &rt_bgra }, .blend = 1, .wm = 9 },
        { s_bgra } },
   };
   const int nx2 = (int)(sizeof(x2) / sizeof(x2[0]));
   for (int i = 0; i < nx2; i++) {
      squeued += gpu_rdraw(conn, dst_xr2, &x2[i].r, x2[i].ts);
      if (getenv("FLUSH_EACH"))
         mfws_flush();
      ref_draw(ref_xr2_bgra, 64, 0, &x2[i].r);
      for (int p = 0; p < 64 * 64; p++)
         if ((ref_xr2_bgra[p] >> 24) == 0u)
            ref_xr2_bgra[p] = 0u;
   }

   /* Wave 4B float SDF pipeline: SDF_OUT (RSD) -> SDF_OUT + SDFU (RSD) into RGBA16F, then SDF_RIM + SDF_DKF */
   struct mf_bo *sdf_bo = mf_bo_create(&g_dev, 64 * 8 * 64, "sdf_f16");
   if (!sdf_bo) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   __fp16 *sdf_p = sdf_bo->map;
   __fp16 ref_sdf[64 * 64 * 4];
   memset(sdf_p, 0, 64 * 8 * 64);
   memset(ref_sdf, 0, sizeof(ref_sdf));
   struct mfws_surface dst_sdf = surf(sdf_bo, 64, 64, 64 * 8, 8);
   dst_sdf.fmt = MFWS_FMT_RGBA16F;
   struct rdraw sdf_r0 = {
      RECT(0, 0, 64, 64), .uv = { { -32, -32, 32, 32 } }, .col = { 1, 1, 1, 1 },
      .op = MFWS_OP_SDF_OUT, .in = { MFWS_IN_RSD }, .blend = MFWS_BLEND_NONE,
      .st = { { 20.0f, 18.0f, 0, 0.25f, 1, 0, 0, 1 } },
   };
   struct rdraw sdf_r1 = {
      RECT(0, 0, 64, 64), .uv = { { -22, -26, 42, 38 } }, .col = { 1, 1, 1, 1 },
      .op = MFWS_OP_SDF_OUT, .in = { MFWS_IN_RSD }, .blend = MFWS_BLEND_SDFU, .sdf_k = 6.0f,
      .st = { { 12.0f, 10.0f, 0, 0.0f, 1, 0, 0, 1, 0, 0, 0, 0 } },
   };
   squeued += gpu_rdraw(conn, dst_sdf, &sdf_r0, NULL);
   squeued += gpu_rdraw(conn, dst_sdf, &sdf_r1, NULL);
   for (int y = 0; y < 64; y++)
      for (int x = 0; x < 64; x++) {
         float s0[4], s1[4], d0[4], o[4];
         ref_sdf_image(-32.0f + (x + 0.5f), -32.0f + (y + 0.5f), sdf_r0.st[0], s0);
         for (int c = 0; c < 4; c++) d0[c] = (float)((__fp16)s0[c]);
         ref_sdf_image(-22.0f + (x + 0.5f), -26.0f + (y + 0.5f), sdf_r1.st[0], s1);
         float kk = ref_satf(0.5f - 0.5f * (s1[1] * d0[1] + s1[2] * d0[2])) * sdf_r1.sdf_k;
         float h = kk > 0.0f ? ref_satf((d0[0] - s1[0]) * 0.5f / kk + 0.5f) : (s1[0] < d0[0] ? 1.0f : 0.0f);
         o[0] = d0[0] + (s1[0] - d0[0]) * h - kk * h * (1.0f - h);
         o[1] = d0[1] + (s1[1] - d0[1]) * h;
         o[2] = d0[2] + (s1[2] - d0[2]) * h;
         o[3] = 1.0f;
         for (int c = 0; c < 4; c++) ref_sdf[(y * 64 + x) * 4 + c] = (__fp16)o[c];
      }
   struct mfws_surface s_sdf_raw = surf(sdf_bo, 64, 64, 64 * 8, 8);
   s_sdf_raw.fmt = MFWS_FMT_RGBA16F_RAW;
   s_sdf_raw.normalized = 1;
   s_sdf_raw.linear = 1;
   const struct rtex rt_sdf_raw = { (const uint8_t *)ref_sdf, 64, 64, 64 * 8, MFWS_FMT_RGBA16F_RAW, 1, 1, NULL, 0 };
   struct stage_case sdf_c[2] = {
      { "sdf_rim rect", { RECT(192, 64, 64, 64), .uv = { { -1.2f, -1.2f, 1.2f, 1.2f } }, .col = { .9f, .8f, .3f, .9f },
                         .op = MFWS_OP_SDF_RIM, .in = { MFWS_IN_REF },
                         .hk = { 0.25f, 1.0f }, .blend = 1 } },
      { "sdf_dkf glass", { RECT(192, 128, 64, 64), .uv = { { 0, 0, 1, 1 } }, .col = { 1, 1, 1, 1 },
                           .op = MFWS_OP_SDF_DKF, .in = { MFWS_IN_TEX }, .t = { &rt_sdf_raw },
                           .hk = { 6.0f, 0.1f, 0.5f, 0.707f, -0.707f, 5.0f, 0.15f, 0.4f, 0, 0, 1.0f, 0.0f,
                                   3.0f, 0.2f, 0.3f, 2.5f, 0.2f, 0.3f, 1.0f, 0,
                                   0.9f, 0.95f, 1.0f, 0.9f, 0.4f, 0.5f, 0.7f, 0.6f },
                           .blend = 1 }, { s_sdf_raw } },
   };
   for (int i = 0; i < 2; i++) {
      squeued += gpu_rdraw(conn, dst4, &sdf_c[i].r, sdf_c[i].ts);
      ref_draw(ref4, 256, 0, &sdf_c[i].r);
   }

   /* Wave 5A: 1-plane RGB10A8_2P_XR10 target (pf=550 without alpha plane) */
   struct mf_bo *xr1d = mf_bo_create(&g_dev, 64 * 4 * 64, "xr10_1p_dst");
   /* Wave 5B: 4 async-pipelined targets testing mfws_clear, MFWS_OP_COPY_CLAMP (modes 0/1/2/3, raw f16), NSUB=4 */
   struct mf_bo *p5_bo[4] = {
      mf_bo_create(&g_dev, 64 * 4 * 64, "p5_blit_bgra"),
      mf_bo_create(&g_dev, 64 * 4 * 64, "p5_mip_bgra"),
      mf_bo_create(&g_dev, 64 * 8 * 64, "p5_blit_f16"),
      mf_bo_create(&g_dev, 64 * 4 * 64, "p5_cap_bgra"),
   };
   if (!xr1d || !p5_bo[0] || !p5_bo[1] || !p5_bo[2] || !p5_bo[3]) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   uint32_t *xr1_c = xr1d->map;
   uint32_t ref_xr1_bgra[64 * 64];
   for (int y = 0; y < 64; y++)
      for (int x = 0; x < 64; x++) {
         if (((x + y) & 7) == 0) {
            xr1_c[y * 64 + x] = 0u;
            ref_xr1_bgra[y * 64 + x] = 0u;
         } else if (((x + y) & 7) == 1) {
            xr1_c[y * 64 + x] = (384u << 20) | (384u << 10) | 384u;
            ref_xr1_bgra[y * 64 + x] = 0u;
         } else {
            uint32_t r8 = (uint32_t)(x * 4), g8 = (uint32_t)(y * 4), b8 = 120u;
            xr1_c[y * 64 + x] = (u8_to_xr10(r8 / 255.0f) << 20) | (u8_to_xr10(g8 / 255.0f) << 10) |
                                u8_to_xr10(b8 / 255.0f);
            ref_xr1_bgra[y * 64 + x] = 0xff000000u | (r8 << 16) | (g8 << 8) | b8;
         }
      }
   struct mfws_surface dst_xr1 = surf(xr1d, 64, 64, 64 * 4, 4);
   dst_xr1.fmt = MFWS_FMT_XR10_1P;
   struct stage_case x1c[] = {
      { "xr1p dst replace", { RECT(0, 0, 32, 32), .col = { .7f, .3f, .2f, 1.0f }, .op = MFWS_OP_COLOR, .blend = 0 } },
      { "xr1p dst zero a", { RECT(32, 0, 32, 32), .col = { .5f, .5f, .5f, 0.0f }, .op = MFWS_OP_COLOR, .blend = 0 } },
      { "xr1p dst sover", { RECT(0, 32, 64, 32), .col = { .4f, .2f, .5f, .5f }, .op = MFWS_OP_COLOR, .blend = 1 } },
   };
   const int nx1 = (int)(sizeof(x1c) / sizeof(x1c[0]));
   for (int i = 0; i < nx1; i++) {
      squeued += gpu_rdraw(conn, dst_xr1, &x1c[i].r, x1c[i].ts);
      ref_draw(ref_xr1_bgra, 64, 0, &x1c[i].r);
      for (int p = 0; p < 64 * 64; p++) {
         uint32_t v = ref_xr1_bgra[p];
         if ((v >> 24) == 0u || (((v >> 16) & 255u) < 4u && ((v >> 8) & 255u) < 4u && (v & 255u) < 4u))
            ref_xr1_bgra[p] = 0u;
         else
            ref_xr1_bgra[p] = 0xff000000u | (v & 0x00ffffffu);
      }
   }
   mfws_submit_async();

   /* Wave 5B: 4 back-to-back async passes across 4 distinct BOs (slot 0..3) */
   struct mfws_surface dst_p5[4] = {
      surf(p5_bo[0], 64, 64, 64 * 4, 4),
      surf(p5_bo[1], 64, 64, 64 * 4, 4),
      surf(p5_bo[2], 64, 64, 64 * 8, 8),
      surf(p5_bo[3], 64, 64, 64 * 4, 4),
   };
   dst_p5[2].fmt = MFWS_FMT_RGBA16F;
   uint32_t ref_p5_0[64 * 64], ref_p5_1[64 * 64], ref_p5_3[64 * 64];
   __fp16 ref_p5_2[64 * 64 * 4];
   memset(p5_bo[0]->map, 0xaa, 64 * 4 * 64);
   memset(p5_bo[1]->map, 0x55, 64 * 4 * 64);
   memset(p5_bo[2]->map, 0x33, 64 * 8 * 64);
   memset(p5_bo[3]->map, 0x77, 64 * 4 * 64);

   /* Pass 0: mfws_clear + sub-rect BGRA8 blit (edge=1) */
   const float clr0[4] = { 0.2f, 0.4f, 0.6f, 0.8f };
   squeued += mfws_clear(conn, &dst_p5[0], clr0);
   {
      const uint32_t c0 = ((uint32_t)(clr0[3] * 255.0f + 0.5f) << 24) | ((uint32_t)(clr0[0] * 255.0f + 0.5f) << 16) |
                          ((uint32_t)(clr0[1] * 255.0f + 0.5f) << 8) | (uint32_t)(clr0[2] * 255.0f + 0.5f);
      for (int i = 0; i < 64 * 64; i++) ref_p5_0[i] = c0;
      const struct mfws_vertex v[6] = {
         { 10, 12,  8,  6, 0, 0, 1, 1, 1, 1 }, { 42, 12, 40,  6, 0, 0, 1, 1, 1, 1 },
         { 10, 40,  8, 34, 0, 0, 1, 1, 1, 1 }, { 42, 12, 40,  6, 0, 0, 1, 1, 1, 1 },
         { 42, 40, 40, 34, 0, 0, 1, 1, 1, 1 }, { 10, 40,  8, 34, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw cd = { .dst = dst_p5[0], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                              .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                              .copy_rc = { 0, 0, TW - 1, TH - 1 }, .copy_edge = 1,
                              .clip_x0 = 10, .clip_y0 = 12, .clip_x1 = 42, .clip_y1 = 40, .verts = v, .count = 6 };
      cd.tex[0].normalized = 0; cd.tex[0].linear = 0;
      squeued += mfws_draw(conn, &cd);
      const uint32_t *sb = tex->map;
      for (int y = 0; y < 28; y++)
         for (int x = 0; x < 32; x++)
            ref_p5_0[(12 + y) * 64 + (10 + x)] = sb[(6 + y) * TW + (8 + x)];
   }
   mfws_submit_async();

   /* Pass 1: copy_base_mip transparent (edge=0) on top half + mirror (edge=2) on bottom half */
   const float clr1[4] = { 0.1f, 0.1f, 0.1f, 1.0f };
   squeued += mfws_clear(conn, &dst_p5[1], clr1);
   {
      const uint32_t *sb = tex->map;
      /* top half [0..64) x [0..32): edge=0 transparent, org=(-8,-6), rc=(4,4,40,22) */
      const struct mfws_vertex v0[6] = {
         { 0,  0, -8, -6, 0, 0, 1, 1, 1, 1 }, { 64,  0, 56, -6, 0, 0, 1, 1, 1, 1 },
         { 0, 32, -8, 26, 0, 0, 1, 1, 1, 1 }, { 64,  0, 56, -6, 0, 0, 1, 1, 1, 1 },
         { 64, 32, 56, 26, 0, 0, 1, 1, 1, 1 }, { 0, 32, -8, 26, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw cd0 = { .dst = dst_p5[1], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                               .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                               .copy_rc = { 4, 4, 40, 22 }, .copy_edge = 0,
                               .clip_x0 = 0, .clip_y0 = 0, .clip_x1 = 64, .clip_y1 = 32, .verts = v0, .count = 6 };
      cd0.tex[0].normalized = 0; cd0.tex[0].linear = 0;
      squeued += mfws_draw(conn, &cd0);
      for (int py = 0; py < 32; py++)
         for (int px = 0; px < 64; px++) {
            int sx = px - 8, sy = py - 6;
            ref_p5_1[py * 64 + px] = (sx >= 4 && sx <= 40 && sy >= 4 && sy <= 22) ? sb[sy * TW + sx] : 0u;
         }
      /* bottom half [0..64) x [32..64): edge=2 mirror, org=(-10,-38), rc=(6,6,34,26) */
      const struct mfws_vertex v1[6] = {
         { 0, 32, -10, -6, 0, 0, 1, 1, 1, 1 }, { 64, 32, 54, -6, 0, 0, 1, 1, 1, 1 },
         { 0, 64, -10, 26, 0, 0, 1, 1, 1, 1 }, { 64, 32, 54, -6, 0, 0, 1, 1, 1, 1 },
         { 64, 64, 54, 26, 0, 0, 1, 1, 1, 1 }, { 0, 64, -10, 26, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw cd1 = { .dst = dst_p5[1], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                               .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                               .copy_rc = { 6, 6, 34, 26 }, .copy_edge = 2,
                               .clip_x0 = 0, .clip_y0 = 32, .clip_x1 = 64, .clip_y1 = 64, .verts = v1, .count = 6 };
      cd1.tex[0].normalized = 0; cd1.tex[0].linear = 0;
      squeued += mfws_draw(conn, &cd1);
      for (int py = 32; py < 64; py++)
         for (int px = 0; px < 64; px++) {
            int sx = px - 10, sy = (py - 32) - 6;
            if (!(sx >= 6 && sx <= 34 && sy >= 6 && sy <= 26)) {
               if (sx < 6) sx = 12 - sx;
               if (sx > 34) sx = 68 - sx;
               if (sy < 6) sy = 12 - sy;
               if (sy > 26) sy = 52 - sy;
            }
            if (sx < 6) sx = 6; if (sx > 34) sx = 34;
            if (sy < 6) sy = 6; if (sy > 26) sy = 26;
            ref_p5_1[py * 64 + px] = sb[sy * TW + sx];
         }
   }
   mfws_submit_async();

   /* Pass 2: mfws_clear + raw unclamped RGBA16F -> RGBA16F blit of sdf_bo (sub-rect 40x40) */
   const float clr2[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
   squeued += mfws_clear(conn, &dst_p5[2], clr2);
   {
      memset(ref_p5_2, 0, sizeof(ref_p5_2));
      const struct mfws_vertex v[6] = {
         { 12,  8,  4, 10, 0, 0, 1, 1, 1, 1 }, { 52,  8, 44, 10, 0, 0, 1, 1, 1, 1 },
         { 12, 48,  4, 50, 0, 0, 1, 1, 1, 1 }, { 52,  8, 44, 10, 0, 0, 1, 1, 1, 1 },
         { 52, 48, 44, 50, 0, 0, 1, 1, 1, 1 }, { 12, 48,  4, 50, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw cd = { .dst = dst_p5[2], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                              .tex = { s_sdf_raw }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                              .copy_rc = { 0, 0, 63, 63 }, .copy_edge = 1,
                              .clip_x0 = 12, .clip_y0 = 8, .clip_x1 = 52, .clip_y1 = 48, .verts = v, .count = 6 };
      cd.tex[0].normalized = 0; cd.tex[0].linear = 0;
      squeued += mfws_draw(conn, &cd);
      for (int y = 0; y < 40; y++)
         for (int x = 0; x < 40; x++)
            for (int c = 0; c < 4; c++)
               ref_p5_2[((8 + y) * 64 + (12 + x)) * 4 + c] = ref_sdf[((10 + y) * 64 + (4 + x)) * 4 + c];
   }
   mfws_submit_async();

   /* Pass 3: float-clamp capture (edge=3) reading p5_bo[0] (GPU->GPU dependency across async slots!) */
   {
      struct mfws_surface s_p5_0 = surf(p5_bo[0], 64, 64, 64 * 4, 4);
      const float offx = -4.25f, offy = -3.75f;
      const float rcx0 = 2.5f, rcy0 = 1.5f, rcx1 = 48.5f, rcy1 = 44.5f;
      const struct mfws_vertex v[6] = {
         { 0,  0, offx,      offy,      0, 0, 1, 1, 1, 1 }, { 64,  0, offx + 64, offy,      0, 0, 1, 1, 1, 1 },
         { 0, 64, offx,      offy + 64, 0, 0, 1, 1, 1, 1 }, { 64,  0, offx + 64, offy,      0, 0, 1, 1, 1, 1 },
         { 64, 64, offx + 64, offy + 64, 0, 0, 1, 1, 1, 1 }, { 0, 64, offx,      offy + 64, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw cd = { .dst = dst_p5[3], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                              .tex = { s_p5_0 }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                              .copy_rc = { rcx0, rcy0, rcx1, rcy1 }, .copy_edge = 3,
                              .clip_x0 = 0, .clip_y0 = 0, .clip_x1 = 64, .clip_y1 = 64, .verts = v, .count = 6 };
      squeued += mfws_draw(conn, &cd);
      for (int py = 0; py < 64; py++)
         for (int px = 0; px < 64; px++) {
            float sx = (float)px + 0.5f + offx, sy = (float)py + 0.5f + offy;
            if (sx < rcx0) sx = rcx0; if (sx > rcx1) sx = rcx1;
            if (sy < rcy0) sy = rcy0; if (sy > rcy1) sy = rcy1;
            int ix = (int)floorf(sx), iy = (int)floorf(sy);
            ref_p5_3[py * 64 + px] = (ix >= 0 && ix < 64 && iy >= 0 && iy < 64) ? ref_p5_0[iy * 64 + ix] : 0u;
         }
   }
   mfws_submit_async();

   /* Wave 6: RV_FS_GLASS_TEX, generalized Kbds_TimgXhu/Bsov, Kbdsd_TimgXh_Isrc, rv_cs_run_blur */
   struct mf_bo *p6_bo[4] = {
      mf_bo_create(&g_dev, 128 * 4 * 64, "p6_glass_xhu"),
      mf_bo_create(&g_dev, 128 * 4 * 64, "p6_cap_ds"),
      mf_bo_create(&g_dev, 128 * 8 * 64, "p6_f16_sover"),
      mf_bo_create(&g_dev, 128 * 4 * 64, "p6_cs_ds"),
   };
   if (!p6_bo[0] || !p6_bo[1] || !p6_bo[2] || !p6_bo[3]) {
      printf("FAIL BO allocation\n");
      return 2;
   }
   struct mfws_surface dst_p6[4] = {
      surf(p6_bo[0], 128, 64, 128 * 4, 4),
      surf(p6_bo[1], 128, 64, 128 * 4, 4),
      surf(p6_bo[2], 128, 64, 128 * 8, 8),
      surf(p6_bo[3], 128, 64, 128 * 4, 4),
   };
   dst_p6[2].fmt = MFWS_FMT_RGBA16F;
   uint32_t ref_p6_0[128 * 64], ref_p6_1[128 * 64], ref_p6_3[128 * 64];
   __fp16 ref_p6_2[128 * 64 * 4];
   const uint32_t *tbg = tex->map;

   /* p6_bo[0]: left 64x64 = glass_tex+bg, middle/right top 64x32 = glass_tex not0, right bottom 64x32 = cap_xhu 2x Y-flip */
   {
      const float bgc[4] = { 0.15f, 0.25f, 0.35f, 1.0f };
      squeued += mfws_clear(conn, &dst_p6[0], bgc);
      uint32_t bg32 = ref_pack_bgra(bgc);
      for (int i = 0; i < 128 * 64; i++) ref_p6_0[i] = bg32;
      /* 1. MFWS_OP_GLASS_TEX with t0 backdrop + t1 RGBA16F SDF + face_cm + glassMlc on [0..64) x [0..64) */
      const float gcm[12] = {
         0.55f, 0.05f, 0.00f, 0.42f,
         0.02f, 0.52f, 0.04f, 0.45f,
         0.00f, 0.03f, 0.56f, 0.48f,
      };
      const float gop = 0.85f, gmlc = 0.65f;
      const struct mfws_vertex vg0[6] = {
         {  0,  0, 0, 0, 0, 0, 1, 1, 1, 1 }, { 64,  0, 1, 0, 1, 0, 1, 1, 1, 1 },
         {  0, 64, 0, 1, 0, 1, 1, 1, 1, 1 }, { 64,  0, 1, 0, 1, 0, 1, 1, 1, 1 },
         { 64, 64, 1, 1, 1, 1, 1, 1, 1, 1 }, {  0, 64, 0, 1, 0, 1, 1, 1, 1, 1 },
      };
      struct mfws_draw dg0 = { .dst = dst_p6[0], .op = MFWS_OP_GLASS_TEX, .in = { MFWS_IN_TEX, MFWS_IN_TEX },
                               .tex = { s_bgra_lin, s_sdf_raw }, .blend = MFWS_BLEND_SOVER, .write_mask = 15,
                               .glass_op = gop, .glass_mlc = gmlc, .glass_cm_ok = 1,
                               .clip_x0 = 0, .clip_y0 = 0, .clip_x1 = 64, .clip_y1 = 64, .verts = vg0, .count = 6 };
      memcpy(dg0.glass_cm, gcm, sizeof(gcm));
      squeued += mfws_draw(conn, &dg0);
      for (int py = 0; py < 64; py++)
         for (int px = 0; px < 64; px++) {
            float u = ((float)px + 0.5f) / 64.0f, v = ((float)py + 0.5f) / 64.0f;
            float sd[4]; ref_sample(&rt_sdf_raw, u, v, sd);
            float aa = 1.0f; /* (1/64)*64 = 1.0 */
            float cov = ref_satf(0.5f - sd[0] / aa) * ref_satf(sd[3]);
            if (cov <= 0.0f) continue;
            float rim = ref_satf(1.0f - fabsf(sd[0] / aa + 1.0f));
            float du = 1.5f / (float)TW, dv = 1.5f / (float)TH;
            float c0[4], c1[4], c2[4], c3[4], c4[4];
            ref_sample(&rt_bgra_lin, u, v, c0);
            ref_sample(&rt_bgra_lin, u - du, v - dv, c1);
            ref_sample(&rt_bgra_lin, u + du, v - dv, c2);
            ref_sample(&rt_bgra_lin, u - du, v + dv, c3);
            ref_sample(&rt_bgra_lin, u + du, v + dv, c4);
            float r = 0.4f * c0[0] + 0.15f * (c1[0] + c2[0] + c3[0] + c4[0]);
            float g = 0.4f * c0[1] + 0.15f * (c1[1] + c2[1] + c3[1] + c4[1]);
            float b = 0.4f * c0[2] + 0.15f * (c1[2] + c2[2] + c3[2] + c4[2]);
            float a0 = 0.4f * c0[3] + 0.15f * (c1[3] + c2[3] + c3[3] + c4[3]);
            if (a0 > 1e-4f && a0 < 0.999f) { r /= a0; g /= a0; b /= a0; }
            float luma = 0.212646f * r + 0.715332f * g + 0.0722046f * b;
            float sv = ref_satf(1.0f - luma * gmlc);
            float kv = 1.0f + 0.300049f * (1.0f - sv);
            float sl = sv * luma;
            float cr = sl + (sv * r - sl) * kv, cg = sl + (sv * g - sl) * kv, cb = sl + (sv * b - sl) * kv;
            float mr = gcm[0] * cr + gcm[1] * cg + gcm[2] * cb + gcm[3];
            float mg = gcm[4] * cr + gcm[5] * cg + gcm[6] * cb + gcm[7];
            float mb = gcm[8] * cr + gcm[9] * cg + gcm[10] * cb + gcm[11];
            r += (mr - r) * gop; g += (mg - g) * gop; b += (mb - b) * gop;
            float rl = 0.22f * rim;
            float s[4] = { ref_satf(r + (1.0f - r) * rl) * cov, ref_satf(g + (1.0f - g) * rl) * cov,
                           ref_satf(b + (1.0f - b) * rl) * cov, cov };
            float d0[4]; ref_cs_get_bgra(ref_p6_0, 128, 64, px, py, d0);
            float o[4]; for (int k = 0; k < 4; k++) o[k] = s[k] + d0[k] * (1.0f - s[3]);
            ref_p6_0[py * 128 + px] = ref_pack_bgra(o);
         }
      /* 2. MFWS_OP_GLASS_TEX without t0 + face_cm bias on [64..128) x [0..32) */
      const struct mfws_vertex vg1[6] = {
         {  64,  0, 0, 0, 0, 0, 1, 1, 1, 1 }, { 128,  0, 0, 0, 1, 0, 1, 1, 1, 1 },
         {  64, 32, 0, 0, 0, 1, 1, 1, 1, 1 }, { 128,  0, 0, 0, 1, 0, 1, 1, 1, 1 },
         { 128, 32, 0, 0, 1, 1, 1, 1, 1, 1 }, {  64, 32, 0, 0, 0, 1, 1, 1, 1, 1 },
      };
      struct mfws_draw dg1 = { .dst = dst_p6[0], .op = MFWS_OP_GLASS_TEX, .in = { MFWS_IN_WHT, MFWS_IN_TEX },
                               .tex = { { 0 }, s_sdf_raw }, .blend = MFWS_BLEND_SOVER, .write_mask = 15,
                               .glass_op = 0.70f, .glass_cm_ok = 1,
                               .clip_x0 = 64, .clip_y0 = 0, .clip_x1 = 128, .clip_y1 = 32, .verts = vg1, .count = 6 };
      memcpy(dg1.glass_cm, gcm, sizeof(gcm));
      squeued += mfws_draw(conn, &dg1);
      for (int py = 0; py < 32; py++)
         for (int px = 64; px < 128; px++) {
            float u = ((float)(px - 64) + 0.5f) / 64.0f, v = ((float)py + 0.5f) / 32.0f;
            float sd[4]; ref_sample(&rt_sdf_raw, u, v, sd);
            float aa = 2.0f; /* max((1/64)*64, (1/32)*64) = 2.0 */
            float cov = ref_satf(0.5f - sd[0] / aa) * ref_satf(sd[3]);
            if (cov <= 0.0f) continue;
            float rim = ref_satf(1.0f - fabsf(sd[0] / aa + 1.0f));
            float rl = 0.25f * rim;
            float a = cov * 0.70f;
            float s[4] = { ref_satf(gcm[3] + (1.0f - gcm[3]) * rl) * a,
                           ref_satf(gcm[7] + (1.0f - gcm[7]) * rl) * a,
                           ref_satf(gcm[11] + (1.0f - gcm[11]) * rl) * a, a };
            float d0[4]; ref_cs_get_bgra(ref_p6_0, 128, 64, px, py, d0);
            float o[4]; for (int k = 0; k < 4; k++) o[k] = s[k] + d0[k] * (1.0f - s[3]);
            ref_p6_0[py * 128 + px] = ref_pack_bgra(o);
         }
      /* 3. Kbds_TimgXhu_Isrc: COPY_CLAMP mode 4 (2x downsample + Y-flip, dx=+2, dy=-2, dstOff=(4,2)) on [64..128)x[32..64) */
      const float qx0 = -124.0f, qy0 = 120.0f, qdx = 2.0f, qdy = -2.0f;
      const int dox = 4, doy = 2;
      const float rcx0 = 2.0f, rcy0 = 2.0f, rcx1 = 60.0f, rcy1 = 60.0f;
      float cu0 = qx0 + qdx * ((float)(64 + dox) - 0.5f), cu1 = qx0 + qdx * ((float)(128 + dox) - 0.5f);
      float cv0 = qy0 + qdy * ((float)(32 + doy) - 0.5f), cv1 = qy0 + qdy * ((float)(64 + doy) - 0.5f);
      const struct mfws_vertex vxhu[6] = {
         {  64, 32, cu0, cv0, 0, 0, 1, 1, 1, 1 }, { 128, 32, cu1, cv0, 0, 0, 1, 1, 1, 1 },
         {  64, 64, cu0, cv1, 0, 0, 1, 1, 1, 1 }, { 128, 32, cu1, cv0, 0, 0, 1, 1, 1, 1 },
         { 128, 64, cu1, cv1, 0, 0, 1, 1, 1, 1 }, {  64, 64, cu0, cv1, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw dxhu = { .dst = dst_p6[0], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                                .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                                .copy_rc = { rcx0, rcy0, rcx1, rcy1 }, .copy_edge = 4,
                                .clip_x0 = 64, .clip_y0 = 32, .clip_x1 = 128, .clip_y1 = 64, .verts = vxhu, .count = 6 };
      dxhu.tex[0].normalized = 0; dxhu.tex[0].linear = 0;
      squeued += mfws_draw(conn, &dxhu);
      for (int py = 32; py < 64; py++)
         for (int px = 64; px < 128; px++) {
            float sx = qx0 + qdx * (float)(px + dox), sy = qy0 + qdy * (float)(py + doy);
            if (sx < rcx0) sx = rcx0; if (sx > rcx1) sx = rcx1;
            if (sy < rcy0) sy = rcy0; if (sy > rcy1) sy = rcy1;
            float o[4]; ref_cs_bilin_bgra(tbg, TW, TH, sx, sy, o);
            ref_p6_0[py * 128 + px] = ref_pack_bgra(o);
         }
   }
   mfws_submit_async();

   /* p6_bo[1]: left 64x64 = Kbdsd_TimgXh_Isrc 4-tap (mode=1), right 64x64 = 16-tap symmetric (mode=2) */
   {
      const float off4[8] = { -1.5f, -0.5f, 1.5f, -0.5f, -1.5f, 0.5f, 1.5f, 0.5f };
      const float w4[4] = { 0.20f, 0.30f, 0.30f, 0.20f };
      const struct mfws_vertex v0[6] = {
         {  0,  0, -2.0f, -2.0f, 0, 0, 1, 1, 1, 1 }, { 64,  0, 62.0f, -2.0f, 0, 0, 1, 1, 1, 1 },
         {  0, 64, -2.0f, 62.0f, 0, 0, 1, 1, 1, 1 }, { 64,  0, 62.0f, -2.0f, 0, 0, 1, 1, 1, 1 },
         { 64, 64, 62.0f, 62.0f, 0, 0, 1, 1, 1, 1 }, {  0, 64, -2.0f, 62.0f, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw d0 = { .dst = dst_p6[1], .op = MFWS_OP_CS_CAP_DS, .in = { MFWS_IN_TEX },
                              .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                              .copy_edge = 1, .clip_x0 = 0, .clip_y0 = 0, .clip_x1 = 64, .clip_y1 = 64,
                              .verts = v0, .count = 6 };
      memcpy(d0.blur_off, off4, sizeof(off4)); memcpy(d0.blur_w, w4, sizeof(w4));
      d0.tex[0].normalized = 0; d0.tex[0].linear = 0;
      squeued += mfws_draw(conn, &d0);
      for (int py = 0; py < 64; py++)
         for (int px = 0; px < 64; px++) {
            float u = -2.0f + (float)px + 0.5f, v = -2.0f + (float)py + 0.5f;
            float o[4] = { 0 };
            for (int k = 0; k < 4; k++) {
               float t[4]; ref_cs_bilin_bgra(tbg, TW, TH, u + off4[2 * k], v + off4[2 * k + 1], t);
               for (int c = 0; c < 4; c++) o[c] += w4[k] * t[c];
            }
            ref_p6_1[py * 128 + px] = ref_pack_bgra(o);
         }
      const struct mfws_vertex v1[6] = {
         {  64,  0, 0.0f, 0.0f, 0, 0, 1, 1, 1, 1 }, { 128,  0, 64.0f, 0.0f, 0, 0, 1, 1, 1, 1 },
         {  64, 64, 0.0f, 64.0f, 0, 0, 1, 1, 1, 1 }, { 128,  0, 64.0f, 0.0f, 0, 0, 1, 1, 1, 1 },
         { 128, 64, 64.0f, 64.0f, 0, 0, 1, 1, 1, 1 }, {  64, 64, 0.0f, 64.0f, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw d1 = { .dst = dst_p6[1], .op = MFWS_OP_CS_CAP_DS, .in = { MFWS_IN_TEX },
                              .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                              .copy_edge = 2, .clip_x0 = 64, .clip_y0 = 0, .clip_x1 = 128, .clip_y1 = 64,
                              .verts = v1, .count = 6 };
      memcpy(d1.blur_off, off4, sizeof(off4));
      d1.tex[0].normalized = 0; d1.tex[0].linear = 0;
      squeued += mfws_draw(conn, &d1);
      for (int py = 0; py < 64; py++)
         for (int px = 64; px < 128; px++) {
            float u = (float)(px - 64) + 0.5f, v = (float)py + 0.5f;
            float o[4] = { 0 };
            for (int qy = 0; qy < 2; qy++)
               for (int qx = 0; qx < 2; qx++)
                  for (int k = 0; k < 4; k++) {
                     float sx = qx ? -1.0f : 1.0f, sy = qy ? -1.0f : 1.0f;
                     float t[4]; ref_cs_bilin_bgra(tbg, TW, TH, u + sx * off4[2 * k], v + sy * off4[2 * k + 1], t);
                     for (int c = 0; c < 4; c++) o[c] += 0.0625f * t[c];
                  }
            ref_p6_1[py * 128 + px] = ref_pack_bgra(o);
         }
   }
   mfws_submit_async();

   /* p6_bo[2] (RGBA16F): left 64x64 = Kbds_TimgBsovXh_Isrc SOVER over HDR dst, right 64x64 = narrow_blur_12 + div_a + edr + SOVER + outside */
   {
      __fp16 *p2 = p6_bo[2]->map;
      for (int i = 0; i < 128 * 64; i++) {
         p2[i * 4 + 0] = ref_p6_2[i * 4 + 0] = (__fp16)1.25f;
         p2[i * 4 + 1] = ref_p6_2[i * 4 + 1] = (__fp16)0.50f;
         p2[i * 4 + 2] = ref_p6_2[i * 4 + 2] = (__fp16)0.25f;
         p2[i * 4 + 3] = ref_p6_2[i * 4 + 3] = (__fp16)1.00f;
      }
      /* left half: COPY_CLAMP mode 4 + SOVER reading s_rgba (semi-transparent) */
      struct mfws_surface s_rgba_cs = s_rgba; s_rgba_cs.normalized = 0; s_rgba_cs.linear = 0;
      const struct mfws_vertex vb[6] = {
         {  0,  0, 0.0f, 0.0f, 0, 0, 1, 1, 1, 1 }, { 64,  0, 64.0f, 0.0f, 0, 0, 1, 1, 1, 1 },
         {  0, 64, 0.0f, 64.0f, 0, 0, 1, 1, 1, 1 }, { 64,  0, 64.0f, 0.0f, 0, 0, 1, 1, 1, 1 },
         { 64, 64, 64.0f, 64.0f, 0, 0, 1, 1, 1, 1 }, {  0, 64, 0.0f, 64.0f, 0, 0, 1, 1, 1, 1 },
      };
      struct mfws_draw db = { .dst = dst_p6[2], .op = MFWS_OP_COPY_CLAMP, .in = { MFWS_IN_TEX },
                              .tex = { s_rgba_cs }, .blend = MFWS_BLEND_SOVER, .write_mask = 15,
                              .copy_rc = { 4.0f, 4.0f, 58.0f, 58.0f }, .copy_edge = 4,
                              .clip_x0 = 0, .clip_y0 = 0, .clip_x1 = 64, .clip_y1 = 64, .verts = vb, .count = 6 };
      squeued += mfws_draw(conn, &db);
      const uint32_t *tr = rgba->map;
      for (int py = 0; py < 64; py++)
         for (int px = 0; px < 64; px++) {
            float sx = (float)px + 0.5f, sy = (float)py + 0.5f;
            if (sx < 4.0f) sx = 4.0f; if (sx > 58.0f) sx = 58.0f;
            if (sy < 4.0f) sy = 4.0f; if (sy > 58.0f) sy = 58.0f;
            float x = sx - 0.5f, y = sy - 0.5f;
            int x0 = (int)floorf(x), y0 = (int)floorf(y);
            float fx = x - x0, fy = y - y0;
            float c4[4][4] = { { 0 } };
            const int xs[4] = { x0, x0 + 1, x0, x0 + 1 }, ys[4] = { y0, y0, y0 + 1, y0 + 1 };
            for (int q = 0; q < 4; q++) {
               if (xs[q] >= 0 && xs[q] < TW && ys[q] >= 0 && ys[q] < TH) {
                  uint32_t p = tr[ys[q] * TW + xs[q]]; /* RGBA8 */
                  c4[q][0] = (p & 255u) / 255.0f; c4[q][1] = ((p >> 8) & 255u) / 255.0f;
                  c4[q][2] = ((p >> 16) & 255u) / 255.0f; c4[q][3] = (p >> 24) / 255.0f;
               }
            }
            float o[4];
            for (int k = 0; k < 4; k++) {
               o[k] = (c4[0][k] * (1.0f - fx) + c4[1][k] * fx) * (1.0f - fy) +
                      (c4[2][k] * (1.0f - fx) + c4[3][k] * fx) * fy;
            }
            float ia = 1.0f - ref_satf(o[3]);
            for (int k = 0; k < 4; k++)
               ref_p6_2[(py * 128 + px) * 4 + k] = (__fp16)(o[k] + (float)ref_p6_2[(py * 128 + px) * 4 + k] * ia);
         }
      /* right half: MFWS_OP_CS_BLUR narrow_blur (pairs=3, div_a=1, edr=1.15, outside=1, SOVER, rc=[72,8,120,56)) */
      const float boff[6] = { 0.5f, 0.0f, 1.5f, 0.0f, 3.0f, 0.0f };
      const float bw[3] = { 0.25f, 0.15f, 0.10f };
      const struct mfws_vertex vnb[6] = {
         {  64,  0, 0.0f, 0.0f,  64,  0, 1, 1, 1, 1 }, { 128,  0, 64.0f, 0.0f, 128,  0, 1, 1, 1, 1 },
         {  64, 64, 0.0f, 64.0f, 64, 64, 1, 1, 1, 1 }, { 128,  0, 64.0f, 0.0f, 128,  0, 1, 1, 1, 1 },
         { 128, 64, 64.0f, 64.0f, 128, 64, 1, 1, 1, 1 }, { 64, 64, 0.0f, 64.0f, 64, 64, 1, 1, 1, 1 },
      };
      struct mfws_draw dnb = { .dst = dst_p6[2], .op = MFWS_OP_CS_BLUR, .in = { MFWS_IN_TEX },
                               .tex = { s_bgra }, .blend = MFWS_BLEND_SOVER, .write_mask = 15,
                               .blur_taps = 3, .blur_div_a = 1, .blur_edr = 1.15f,
                               .copy_rc = { 72, 8, 120, 56 }, .copy_edge = 1,
                               .clip_x0 = 64, .clip_y0 = 0, .clip_x1 = 128, .clip_y1 = 64, .verts = vnb, .count = 6 };
      memcpy(dnb.blur_off, boff, sizeof(boff)); memcpy(dnb.blur_w, bw, sizeof(bw));
      dnb.tex[0].normalized = 0; dnb.tex[0].linear = 0;
      squeued += mfws_draw(conn, &dnb);
      for (int py = 0; py < 64; py++)
         for (int px = 64; px < 128; px++) {
            float cx = (float)(px - 64) + 0.5f, cy = (float)py + 0.5f;
            float o[4] = { 0 };
            if (px >= 72 && py >= 8 && px < 120 && py < 56) {
               for (int k = 0; k < 3; k++) {
                  float a[4], b[4];
                  ref_cs_bilin_bgra(tbg, TW, TH, cx - boff[2 * k], cy - boff[2 * k + 1], a);
                  ref_cs_bilin_bgra(tbg, TW, TH, cx + boff[2 * k], cy + boff[2 * k + 1], b);
                  for (int c = 0; c < 4; c++) o[c] += bw[k] * (a[c] + b[c]);
               }
               float inv = 1.0f / (o[3] > 0.001f ? o[3] : 0.001f);
               for (int c = 0; c < 4; c++) o[c] *= inv;
               for (int c = 0; c < 3; c++) o[c] *= 1.15f;
            } else {
               ref_cs_bilin_bgra(tbg, TW, TH, cx, cy, o);
            }
            float ia = 1.0f - ref_satf(o[3]);
            for (int k = 0; k < 4; k++)
               ref_p6_2[(py * 128 + px) * 4 + k] = (__fp16)(o[k] + (float)ref_p6_2[(py * 128 + px) * 4 + k] * ia);
         }
   }
   mfws_submit_async();

   /* p6_bo[3] (BGRA8): 4 quadrants testing CS_BLUR copy(0), ds3(10), ds4(11), ds8(13) */
   {
      const struct { int x0, y0, x1, y1, mode, n; float scale; } qs[4] = {
         {  0,  0,  64, 32,   0, 1, 1.0f }, /* blur_copy_compute (outside=0, rc=[4,4,60,28)) */
         { 64,  0, 128, 32, 103, 3, 2.0f }, /* downsample_3 */
         {  0, 32,  64, 64, 104, 4, 2.0f }, /* downsample_4 */
         { 64, 32, 128, 64, 108, 8, 2.0f }, /* downsample_8 */
      };
      for (int q = 0; q < 4; q++) {
         float fx0 = (float)qs[q].x0, fy0 = (float)qs[q].y0, fx1 = (float)qs[q].x1, fy1 = (float)qs[q].y1;
         float u1 = (fx1 - fx0) * qs[q].scale, v1 = (fy1 - fy0) * qs[q].scale;
         const struct mfws_vertex vq[6] = {
            { fx0, fy0, 0,  0, fx0, fy0, 1, 1, 1, 1 }, { fx1, fy0, u1, 0, fx1, fy0, 1, 1, 1, 1 },
            { fx0, fy1, 0, v1, fx0, fy1, 1, 1, 1, 1 }, { fx1, fy0, u1, 0, fx1, fy0, 1, 1, 1, 1 },
            { fx1, fy1, u1, v1, fx1, fy1, 1, 1, 1, 1 }, { fx0, fy1, 0, v1, fx0, fy1, 1, 1, 1, 1 },
         };
         int r0 = q == 0 ? 4 : qs[q].x0, r1 = q == 0 ? 4 : qs[q].y0;
         int r2 = q == 0 ? 60 : qs[q].x1, r3 = q == 0 ? 28 : qs[q].y1;
         struct mfws_draw dq = { .dst = dst_p6[3], .op = MFWS_OP_CS_BLUR, .in = { MFWS_IN_TEX },
                                 .tex = { s_bgra }, .blend = MFWS_BLEND_NONE, .write_mask = 15,
                                 .blur_taps = qs[q].mode, .blur_edr = 1.0f,
                                 .copy_rc = { (float)r0, (float)r1, (float)r2, (float)r3 }, .copy_edge = 0,
                                 .clip_x0 = qs[q].x0, .clip_y0 = qs[q].y0, .clip_x1 = qs[q].x1, .clip_y1 = qs[q].y1,
                                 .verts = vq, .count = 6 };
         dq.tex[0].normalized = 0; dq.tex[0].linear = 0;
         squeued += mfws_draw(conn, &dq);
         for (int py = qs[q].y0; py < qs[q].y1; py++)
            for (int px = qs[q].x0; px < qs[q].x1; px++) {
               float cx = ((float)(px - qs[q].x0) + 0.5f) * qs[q].scale;
               float cy = ((float)(py - qs[q].y0) + 0.5f) * qs[q].scale;
               float o[4] = { 0 };
               if (px >= r0 && py >= r1 && px < r2 && py < r3) {
                  if (qs[q].mode == 0) {
                     ref_cs_bilin_bgra(tbg, TW, TH, cx, cy, o);
                  } else {
                     int n = qs[q].n;
                     int ix0 = (int)floorf(cx - 0.5f * (float)n + 0.5f);
                     int iy0 = (int)floorf(cy - 0.5f * (float)n + 0.5f);
                     for (int j = 0; j < n; j++)
                        for (int i = 0; i < n; i++) {
                           float t[4]; ref_cs_get_bgra(tbg, TW, TH, ix0 + i, iy0 + j, t);
                           for (int c = 0; c < 4; c++) o[c] += t[c];
                        }
                     float inv = 1.0f / (float)(n * n);
                     for (int c = 0; c < 4; c++) o[c] *= inv;
                  }
               }
               ref_p6_3[py * 128 + px] = ref_pack_bgra(o);
            }
      }
   }
   /* ---- wave 8: 8-bit 4:2:2 Y'CbCr textures (QuartzCore video layers: '2vuy' / 'yuvs' / 'yuvf' as
    * YCBCR8_422_1P(_REV), GBGR422) drawn with op IMG / input XRG into a BGRA8 target ---- */
#define Y8_W 128
#define Y8_H 64
#define Y8_SW 32
#define Y8_SH 16
   struct mf_bo *y8_dst = mf_bo_create(&g_dev, Y8_W * Y8_H * 4, "y8_dst");
   struct mf_bo *y8_src[2] = { mf_bo_create(&g_dev, Y8_SW * 2 * Y8_SH, "y8_2vuy"),
                               mf_bo_create(&g_dev, Y8_SW * 2 * Y8_SH, "y8_yuvs") };
   if (!y8_dst || !y8_src[0] || !y8_src[1]) {
      printf("FAIL BO allocation (wave 8)\n");
      return 2;
   }
   uint32_t *ref_y8 = malloc(Y8_W * Y8_H * 4);
   for (int i = 0; i < Y8_W * Y8_H; i++)
      ((uint32_t *)y8_dst->map)[i] = ref_y8[i] = 0xff102030u;
   srand(49);
   for (int k = 0; k < 2; k++)
      for (int i = 0; i < Y8_SW * 2 * Y8_SH; i++)
         ((uint8_t *)y8_src[k]->map)[i] = (uint8_t)(rand() & 0xff);
   int y8_q = 0, y8_declined = 0;
   {
      struct { int src, fmt, raw, full, linear, normalized; double kr, kb; int x0, y0, w, h; } yc[4] = {
         { 0, MFWS_FMT_YCC422, 0, 0, 1, 1, 0.2126, 0.0722, 0, 0, 64, 32 },      /* 2vuy BT.709, 2x, linear */
         { 1, MFWS_FMT_YCC422_YF, 0, 0, 0, 0, 0.299, 0.114, 64, 0, 32, 16 },    /* yuvs BT.601, 1:1, nearest */
         { 1, MFWS_FMT_YCC422_YF, 0, 1, 1, 1, 0.299, 0.114, 0, 32, 64, 32 },    /* yuvf full range, 2x */
         { 1, MFWS_FMT_YCC422_YF, 1, 0, 1, 1, 0.299, 0.114, 64, 32, 64, 32 },   /* GBGR422 raw, 2x */
      };
      for (int c = 0; c < 4; c++) {
         struct mfws_vertex yv[4];
         const float wc[4] = { 1, 1, 1, 1 };
         const float u1 = yc[c].normalized ? 1.0f : (float)Y8_SW, v1 = yc[c].normalized ? 1.0f : (float)Y8_SH;
         rect(yv, (float)yc[c].x0, (float)yc[c].y0, (float)(yc[c].x0 + yc[c].w), (float)(yc[c].y0 + yc[c].h),
              0, 0, u1, v1, wc);
         memset(&d, 0, sizeof(d));
         d.dst = surf(y8_dst, Y8_W, Y8_H, Y8_W * 4, 4);
         d.op = MFWS_OP_IMG; d.in[0] = MFWS_IN_XRG; d.in[1] = MFWS_IN_WHT; d.blend = MFWS_BLEND_NONE;
         d.tex[0] = surf(y8_src[yc[c].src], Y8_SW, Y8_SH, Y8_SW * 2, 2);
         d.tex[0].fmt = yc[c].fmt; d.tex[0].normalized = yc[c].normalized; d.tex[0].linear = yc[c].linear;
         mfws_ycc_matrix(d.tex[0].ycc, yc[c].raw, yc[c].kr, yc[c].kb, yc[c].full);
         d.clip_x1 = Y8_W; d.clip_y1 = Y8_H;
         d.verts = yv; d.count = 4; d.strip = 1;
         y8_q += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
         struct rtex rt = { y8_src[yc[c].src]->map, Y8_SW, Y8_SH, Y8_SW * 2, yc[c].fmt, 0, yc[c].linear, NULL, 0,
                            d.tex[0].ycc };
         for (int y = yc[c].y0; y < yc[c].y0 + yc[c].h; y++)
            for (int x = yc[c].x0; x < yc[c].x0 + yc[c].w; x++) {
               float sx = (x - yc[c].x0 + 0.5f) * (float)Y8_SW / (float)yc[c].w;
               float sy = (y - yc[c].y0 + 0.5f) * (float)Y8_SH / (float)yc[c].h;
               float o[4];
               ref_sample(&rt, sx, sy, o);
               ref_y8[y * Y8_W + x] = pack(o[0], o[1], o[2], 1.0f);
            }
      }
      /* raw-texel passes (here a blur) must refuse Y'CbCr sources */
      struct mfws_vertex yv[4];
      const float wc[4] = { 1, 1, 1, 1 };
      rect(yv, 0, 0, 8, 8, 0, 0, 1, 1, wc);
      memset(&d, 0, sizeof(d));
      d.dst = surf(y8_dst, Y8_W, Y8_H, Y8_W * 4, 4);
      d.op = MFWS_OP_BLUR; d.in[0] = MFWS_IN_TEX; d.blur_taps = 1; d.blur_w[0] = 1.0f;
      d.tex[0] = surf(y8_src[0], Y8_SW, Y8_SH, Y8_SW * 2, 2);
      d.tex[0].fmt = MFWS_FMT_YCC422; d.tex[0].normalized = 1; d.tex[0].linear = 1;
      mfws_ycc_matrix(d.tex[0].ycc, 0, 0.299, 0.114, 0);
      d.clip_x1 = Y8_W; d.clip_y1 = Y8_H;
      d.verts = yv; d.count = 4; d.strip = 1;
      y8_declined = !mfws_draw(conn, &d);
   }
   printf("w8 ycc: %d of 4 Y'CbCr draws queued, raw-texel blur of a Y'CbCr source %s\n", y8_q,
          y8_declined ? "declined" : "ACCEPTED");
   if (y8_q != 4 || !y8_declined)
      g_fail++;
   mfws_submit_async();

   /* ---- wave 9: 8-bit 2-plane Y'CbCr textures (QuartzCore video layers from '420v'/'420f', '422v',
    * '444v' surfaces as YCBCR8_420_2P / 422_2P / 444_2P: Y' plane + Cb Cr plane in one surface) ---- */
#define Y9_W 128
#define Y9_H 64
#define Y9_SW 32
#define Y9_SH 16
   struct mf_bo *y9_dst = mf_bo_create(&g_dev, Y9_W * Y9_H * 4, "y9_dst");
   /* one surface per chroma layout: Y' plane (pitch 64), chroma plane at offset 2048 (pitch 128) */
   struct mf_bo *y9_src[3] = { mf_bo_create(&g_dev, 8192, "y9_420"), mf_bo_create(&g_dev, 8192, "y9_422"),
                               mf_bo_create(&g_dev, 8192, "y9_444") };
   if (!y9_dst || !y9_src[0] || !y9_src[1] || !y9_src[2]) {
      printf("FAIL BO allocation (wave 9)\n");
      return 2;
   }
   uint32_t *ref_y9 = malloc(Y9_W * Y9_H * 4);
   for (int i = 0; i < Y9_W * Y9_H; i++)
      ((uint32_t *)y9_dst->map)[i] = ref_y9[i] = 0xff302010u;
   srand(4902);
   for (int k = 0; k < 3; k++)
      for (int i = 0; i < 8192; i++)
         ((uint8_t *)y9_src[k]->map)[i] = (uint8_t)(rand() & 0xff);
   int y9_q = 0, y9_declined = 0;
   {
      const int cdim[3][2] = { { Y9_SW / 2, Y9_SH / 2 }, { Y9_SW / 2, Y9_SH }, { Y9_SW, Y9_SH } };
      struct { int src, full, linear, normalized, staged; double kr, kb; int x0, y0, w, h; } yc[4] = {
         { 0, 0, 1, 1, 0, 0.2126, 0.0722, 0, 0, 64, 32 },   /* 420v BT.709, 2x, linear */
         { 0, 1, 0, 0, 0, 0.299, 0.114, 64, 0, 32, 16 },    /* 420f BT.601 full, 1:1, nearest */
         { 1, 0, 1, 1, 0, 0.299, 0.114, 0, 32, 64, 32 },    /* 422v, 2x */
         { 2, 0, 1, 1, 1, 0.2126, 0.0722, 64, 32, 64, 32 }, /* 444v, 2x, CPU-staged planes */
      };
      for (int c = 0; c < 4; c++) {
         struct mfws_vertex yv[4];
         const float wc[4] = { 1, 1, 1, 1 };
         const float u1 = yc[c].normalized ? 1.0f : (float)Y9_SW, v1 = yc[c].normalized ? 1.0f : (float)Y9_SH;
         rect(yv, (float)yc[c].x0, (float)yc[c].y0, (float)(yc[c].x0 + yc[c].w), (float)(yc[c].y0 + yc[c].h),
              0, 0, u1, v1, wc);
         memset(&d, 0, sizeof(d));
         d.dst = surf(y9_dst, Y9_W, Y9_H, Y9_W * 4, 4);
         d.op = MFWS_OP_IMG; d.in[0] = MFWS_IN_XRG; d.in[1] = MFWS_IN_WHT; d.blend = MFWS_BLEND_NONE;
         struct mf_bo *sb = y9_src[yc[c].src];
         d.tex[0] = surf(sb, Y9_SW, Y9_SH, 64, 1);
         d.tex[0].len = 8192;
         d.tex[0].fmt = MFWS_FMT_YCC_2P; d.tex[0].normalized = yc[c].normalized; d.tex[0].linear = yc[c].linear;
         d.tex[0].alpha_off = 2048; d.tex[0].alpha_pitch = 128;
         d.tex[0].c_width = (uint32_t)cdim[yc[c].src][0]; d.tex[0].c_height = (uint32_t)cdim[yc[c].src][1];
         if (yc[c].staged) {
            d.tex[0].handle = 0; d.tex[0].va = 0; d.tex[0].len = 64 * Y9_SH;
            d.tex[0].cpu = sb->map; d.tex[0].alpha_cpu = (const uint8_t *)sb->map + 2048; d.tex[0].alpha_off = 0;
         }
         mfws_ycc_matrix(d.tex[0].ycc, 0, yc[c].kr, yc[c].kb, yc[c].full);
         d.clip_x1 = Y9_W; d.clip_y1 = Y9_H;
         d.verts = yv; d.count = 4; d.strip = 1;
         y9_q += mfws_draw(conn, &d); if (getenv("FLUSH_EACH")) mfws_flush();
         struct rtex rt = { sb->map, Y9_SW, Y9_SH, 64, MFWS_FMT_YCC_2P, 0, yc[c].linear,
                            (const uint8_t *)sb->map + 2048, 128, d.tex[0].ycc, cdim[yc[c].src][0], cdim[yc[c].src][1] };
         for (int y = yc[c].y0; y < yc[c].y0 + yc[c].h; y++)
            for (int x = yc[c].x0; x < yc[c].x0 + yc[c].w; x++) {
               float sx = (x - yc[c].x0 + 0.5f) * (float)Y9_SW / (float)yc[c].w;
               float sy = (y - yc[c].y0 + 0.5f) * (float)Y9_SH / (float)yc[c].h;
               float o[4];
               ref_sample(&rt, sx, sy, o);
               ref_y9[y * Y9_W + x] = pack(o[0], o[1], o[2], 1.0f);
            }
      }
      /* x420 on independent luma/chroma pitches with low padding bits set.
       * Exercise centered chroma, both halfwords, and a misaligned CbCr plane. */
      {
         struct mfws_vertex quad[4];
         const float white[4] = {1,1,1,1};
         rect(quad, 96, 0, 128, 16, 0, 0, 1, 1, white);
         memset(&d, 0, sizeof(d));
         d.dst = surf(y9_dst, Y9_W, Y9_H, Y9_W*4, 4);
         d.op = MFWS_OP_IMG; d.in[0] = MFWS_IN_XRG; d.in[1] = MFWS_IN_WHT;
         d.clip_x1 = Y9_W; d.clip_y1 = Y9_H;
         d.verts = quad; d.count = 4; d.strip = 1;
         struct mfws_surface *t = &d.tex[0];
         *t = surf(y9_src[0], Y9_SW, Y9_SH, 64, 2);
         t->len = 8192; t->fmt = MFWS_FMT_X420; t->normalized = t->linear = 1;
         t->alpha_off = 2048; t->alpha_pitch = 128;
         t->c_width = Y9_SW/2; t->c_height = Y9_SH/2;
         mfws_ycc_matrix(t->ycc, 0, .2126, .0722, 0);
         if (!mfws_draw(conn, &d)) return 1;
         struct rtex rt = { y9_src[0]->map,Y9_SW,Y9_SH,64,MFWS_FMT_X420,0,1,
                            (const uint8_t *)y9_src[0]->map+2048,128,t->ycc,Y9_SW/2,Y9_SH/2 };
         for (int y=0;y<16;y++) for (int x=0;x<32;x++) {
            float o[4];
            ref_sample(&rt,x+.5f,y+.5f,o);
            ref_y9[y*Y9_W+x+96] = pack(o[0],o[1],o[2],1.0f);
         }
         t->alpha_off += 2;
         if (mfws_draw(conn, &d)) return 1;
      }
      /* must decline: a chroma plane at an odd offset (pairs would straddle words), one past the BO,
       * and a raw-texel pass (blur) on a 2-plane source */
      for (int k = 0; k < 3; k++) {
         struct mfws_vertex yv[4];
         const float wc[4] = { 1, 1, 1, 1 };
         rect(yv, 0, 0, 8, 8, 0, 0, 1, 1, wc);
         memset(&d, 0, sizeof(d));
         d.dst = surf(y9_dst, Y9_W, Y9_H, Y9_W * 4, 4);
         d.op = k == 2 ? MFWS_OP_BLUR : MFWS_OP_IMG; d.in[0] = k == 2 ? MFWS_IN_TEX : MFWS_IN_XRG; d.in[1] = MFWS_IN_WHT;
         if (k == 2) { d.blur_taps = 1; d.blur_w[0] = 1.0f; }
         d.tex[0] = surf(y9_src[0], Y9_SW, Y9_SH, 64, 1);
         d.tex[0].len = 8192;
         d.tex[0].fmt = MFWS_FMT_YCC_2P; d.tex[0].normalized = 1; d.tex[0].linear = 1;
         d.tex[0].alpha_off = k == 0 ? 2049 : k == 1 ? 8192 - 128 * 4 : 2048; d.tex[0].alpha_pitch = 128;
         d.tex[0].c_width = Y9_SW / 2; d.tex[0].c_height = Y9_SH / 2;
         mfws_ycc_matrix(d.tex[0].ycc, 0, 0.299, 0.114, 0);
         d.clip_x1 = Y9_W; d.clip_y1 = Y9_H;
         d.verts = yv; d.count = 4; d.strip = 1;
         y9_declined += !mfws_draw(conn, &d);
      }
   }
   printf("w9 ycc 2-plane: %d of 4 draws queued, %d of 3 bad draws (odd chroma offset, chroma past the BO, "
          "blur) declined\n", y9_q, y9_declined);
   if (y9_q != 4 || y9_declined != 3)
      g_fail++;
   mfws_submit_async();

   mfws_flush();
   printf("%s\n", mfws_stats());
   const int expect_sq = ncases + 2 + nxc + nxx + nw2 + nxf + 1 /* unbounded Bvcm */ + nw3 + 3 + nx2 + 4 + nx1 + 8 + 12;
   if (queued != 7 || squeued != expect_sq) {
      printf("FAIL only %d of 7 + %d of %d draws were taken by the GPU path\n", queued, squeued, expect_sq);
      g_fail++;
   }
   if (hw) {
      int sb = 0;
      for (int i = 0; i < ncases; i++)
         sb += compare_region(cases[i].name, fb, ref, W, cases[i].r.x0, cases[i].r.y0, cases[i].r.x1,
                              cases[i].r.y1, 2) > 0;
      sb += compare_region("rgba8 target", t2p, ref2, 64, 0, 0, 64, 64, 2) > 0;
      for (int i = 0; i < nxc; i++)
         sb += compare_region(xc[i].name, fb, ref, W, xc[i].r.x0, xc[i].r.y0, xc[i].r.x1, xc[i].r.y1, 2) > 0;
      for (int i = 0; i < nw2; i++)
         sb += compare_region(w2[i].name, t3p, ref3, 256, w2[i].r.x0, w2[i].r.y0, w2[i].r.x1, w2[i].r.y1, 2) > 0;
      for (int i = 0; i < nw3; i++) {
         if (i >= 6 && i < 9) continue; /* intermediate passes of chained DST */
         sb += compare_region(w3[i].name, t4p, ref4, 256, w3[i].r.x0, w3[i].r.y0, w3[i].r.x1, w3[i].r.y1, 2) > 0;
      }
      for (int i = 0; i < 3; i++)
         sb += compare_region(big_c[i].name, t4p, ref4, 256, big_c[i].r.x0, big_c[i].r.y0, big_c[i].r.x1,
                              big_c[i].r.y1, 2) > 0;
      {
         int n = 0, rb = 0;
         float g0[4] = { 0 }, w0[4] = { 0 };
         for (int p = 0; p < 64 * 64; p++) {
            const __fp16 *g = &sdf_p[p * 4], *w = &ref_sdf[p * 4];
            int bad = 0;
            for (int c = 0; c < 4; c++) {
               float dd = fabsf((float)g[c] - (float)w[c]);
               if (dd > (c == 0 ? 0.1f : 0.02f)) bad = 1;
            }
            n++;
            if (bad) {
               if (!rb) for (int c = 0; c < 4; c++) { g0[c] = (float)g[c]; w0[c] = (float)w[c]; }
               rb++;
            }
         }
         printf("  %-22s %5d of %5d wrong", "sdf_out+union f16", rb, n);
         if (rb)
            printf(" (first: got %.3f,%.3f,%.3f,%.3f want %.3f,%.3f,%.3f,%.3f)",
                   g0[0], g0[1], g0[2], g0[3], w0[0], w0[1], w0[2], w0[3]);
         printf("\n");
         sb += rb > 0;
      }
      for (int i = 0; i < 2; i++)
         sb += compare_region(sdf_c[i].name, t4p, ref4, 256, sdf_c[i].r.x0, sdf_c[i].r.y0, sdf_c[i].r.x1,
                              sdf_c[i].r.y1, i == 0 ? 4 : 2) > 0;
      for (int i = 0; i < nx2; i++) {
         int n = 0, rb = 0;
         uint32_t g0 = 0, w0 = 0;
         for (int y = x2[i].r.y0; y < x2[i].r.y1; y++)
            for (int x = x2[i].r.x0; x < x2[i].r.x1; x++) {
               uint32_t gw = xr2_c[y * 64 + x];
               uint8_t ga = xr2_a[y * 64 + x];
               uint32_t got = ga ? (((uint32_t)ga << 24) | ((uint32_t)xr10_u8(gw >> 20) << 16) |
                                    ((uint32_t)xr10_u8(gw >> 10) << 8) | (uint32_t)xr10_u8(gw)) : 0u;
               uint32_t want = ref_xr2_bgra[y * 64 + x];
               int bad = !close_px(got, want, 2);
               if (!ga && gw != ((384u << 20) | (384u << 10) | 384u)) bad = 1;
               if ((gw >> 30) != 0) bad = 1;
               n++;
               if (bad) {
                  if (!rb) { g0 = got; w0 = want; }
                  rb++;
               }
            }
         printf("  %-22s %5d of %5d wrong", x2[i].name, rb, n);
         if (rb)
            printf(" (first: got 0x%08x want 0x%08x)", g0, w0);
         printf("\n");
         sb += rb > 0;
      }
      for (int i = 0; i < nxx; i++) {
         /* compare the decoded 8-bit channels */
         int n = 0, rb = 0;
         uint32_t g0 = 0, w0 = 0;
         for (int y = xx[i].r.y0; y < xx[i].r.y1; y++)
            for (int x = xx[i].r.x0; x < xx[i].r.x1; x++) {
               const uint32_t g = xrp[y * 64 + x], w = refx[y * 64 + x];
               int bad = 0;
               for (int sh = 0; sh < 30; sh += 10) {
                  float dd = xr10_u8(g >> sh) - xr10_u8(w >> sh);
                  bad |= dd > 2 || dd < -2;
               }
               bad |= (g >> 30) != 0;
               n++;
               if (bad) {
                  if (!rb) { g0 = g; w0 = w; }
                  rb++;
               }
            }
         printf("  %-22s %5d of %5d wrong", xx[i].name, rb, n);
         if (rb)
            printf(" (first: got 0x%08x want 0x%08x)", g0, w0);
         printf("\n");
         sb += rb > 0;
      }
      for (int i = 0; i < nxf; i++) {
         int n = 0, rb = 0;
         float g0[4] = { 0 }, w0[4] = { 0 };
         for (int y = xf[i].r.y0; y < xf[i].r.y1; y++)
            for (int x = xf[i].r.x0; x < xf[i].r.x1; x++) {
               const __fp16 *g = &f16p[(y * 64 + x) * 4], *w = &reff[(y * 64 + x) * 4];
               int bad = 0;
               for (int c = 0; c < 4; c++) {
                  float dd = (float)g[c] - (float)w[c];
                  if (dd > 0.015f || dd < -0.015f) bad = 1;
               }
               n++;
               if (bad) {
                  if (!rb) for (int c = 0; c < 4; c++) { g0[c] = (float)g[c]; w0[c] = (float)w[c]; }
                  rb++;
               }
            }
         printf("  %-22s %5d of %5d wrong", xf[i].name, rb, n);
         if (rb)
            printf(" (first: got %.3f,%.3f,%.3f,%.3f want %.3f,%.3f,%.3f,%.3f)",
                   g0[0], g0[1], g0[2], g0[3], w0[0], w0[1], w0[2], w0[3]);
         printf("\n");
         sb += rb > 0;
      }
      for (int i = 0; i < nx1; i++) {
         int n = 0, rb = 0;
         uint32_t g0 = 0, w0 = 0;
         for (int y = x1c[i].r.y0; y < x1c[i].r.y1; y++)
            for (int x = x1c[i].r.x0; x < x1c[i].r.x1; x++) {
               uint32_t gw = xr1_c[y * 64 + x];
               uint32_t r8 = (uint32_t)xr10_u8(gw >> 20), g8 = (uint32_t)xr10_u8(gw >> 10), b8 = (uint32_t)xr10_u8(gw);
               uint32_t got = (gw == 0u || (r8 < 4u && g8 < 4u && b8 < 4u)) ? 0u : (0xff000000u | (r8 << 16) | (g8 << 8) | b8);
               uint32_t want = ref_xr1_bgra[y * 64 + x];
               int bad = !close_px(got, want, 2);
               if (want == 0u && gw != 0u) bad = 1;
               if ((gw >> 30) != 0) bad = 1;
               n++;
               if (bad) {
                  if (!rb) { g0 = gw; w0 = want; }
                  rb++;
               }
            }
         printf("  %-22s %5d of %5d wrong", x1c[i].name, rb, n);
         if (rb)
            printf(" (first: got 0x%08x want 0x%08x)", g0, w0);
         printf("\n");
         sb += rb > 0;
      }
      sb += compare_region("p5 clear+blit bgra", p5_bo[0]->map, ref_p5_0, 64, 0, 0, 64, 64, 1) > 0;
      sb += compare_region("p5 mip zero+mirror", p5_bo[1]->map, ref_p5_1, 64, 0, 0, 64, 64, 1) > 0;
      {
         const __fp16 *gp = p5_bo[2]->map;
         int n = 0, rb = 0;
         float g0[4] = { 0 }, w0[4] = { 0 };
         for (int p = 0; p < 64 * 64; p++) {
            int bad = 0;
            for (int c = 0; c < 4; c++) {
               float dd = fabsf((float)gp[p * 4 + c] - (float)ref_p5_2[p * 4 + c]);
               if (dd > 0.1f) bad = 1;
            }
            n++;
            if (bad) {
               if (!rb) for (int c = 0; c < 4; c++) { g0[c] = (float)gp[p * 4 + c]; w0[c] = (float)ref_p5_2[p * 4 + c]; }
               rb++;
            }
         }
         printf("  %-22s %5d of %5d wrong", "p5 clear+blit f16raw", rb, n);
         if (rb)
            printf(" (first: got %.3f,%.3f,%.3f,%.3f want %.3f,%.3f,%.3f,%.3f)",
                   g0[0], g0[1], g0[2], g0[3], w0[0], w0[1], w0[2], w0[3]);
         printf("\n");
         sb += rb > 0;
      }
      sb += compare_region("p5 cap async chain", p5_bo[3]->map, ref_p5_3, 64, 0, 0, 64, 64, 1) > 0;
      sb += compare_region("w6 glass_tex+bg", p6_bo[0]->map, ref_p6_0, 128, 0, 0, 64, 64, 2) > 0;
      sb += compare_region("w6 glass_tex not0", p6_bo[0]->map, ref_p6_0, 128, 64, 0, 128, 32, 2) > 0;
      sb += compare_region("w6 cap_xhu 2x flip", p6_bo[0]->map, ref_p6_0, 128, 64, 32, 128, 64, 2) > 0;
      sb += compare_region("w6 cap_ds 4-tap", p6_bo[1]->map, ref_p6_1, 128, 0, 0, 64, 64, 2) > 0;
      sb += compare_region("w6 cap_ds 16-tap", p6_bo[1]->map, ref_p6_1, 128, 64, 0, 128, 64, 2) > 0;
      {
         const __fp16 *gp = p6_bo[2]->map;
         for (int h = 0; h < 2; h++) {
            int n = 0, rb = 0;
            float g0[4] = { 0 }, w0[4] = { 0 };
            for (int py = 0; py < 64; py++)
               for (int px = h * 64; px < (h + 1) * 64; px++) {
                  int p = py * 128 + px;
                  int bad = 0;
                  for (int c = 0; c < 4; c++) {
                     float dd = fabsf((float)gp[p * 4 + c] - (float)ref_p6_2[p * 4 + c]);
                     if (dd > 0.02f) bad = 1;
                  }
                  n++;
                  if (bad) {
                     if (!rb) for (int c = 0; c < 4; c++) { g0[c] = (float)gp[p * 4 + c]; w0[c] = (float)ref_p6_2[p * 4 + c]; }
                     rb++;
                  }
               }
            printf("  %-22s %5d of %5d wrong", h == 0 ? "w6 cap_bsov f16" : "w6 cs_narrow3+sover", rb, n);
            if (rb)
               printf(" (first: got %.3f,%.3f,%.3f,%.3f want %.3f,%.3f,%.3f,%.3f)",
                      g0[0], g0[1], g0[2], g0[3], w0[0], w0[1], w0[2], w0[3]);
            printf("\n");
            sb += rb > 0;
         }
      }
      sb += compare_region("w6 cs_blur copy", p6_bo[3]->map, ref_p6_3, 128, 0, 0, 64, 32, 2) > 0;
      sb += compare_region("w6 cs_ds3", p6_bo[3]->map, ref_p6_3, 128, 64, 0, 128, 32, 2) > 0;
      sb += compare_region("w6 cs_ds4", p6_bo[3]->map, ref_p6_3, 128, 0, 32, 64, 64, 2) > 0;
      sb += compare_region("w6 cs_ds8", p6_bo[3]->map, ref_p6_3, 128, 64, 32, 128, 64, 2) > 0;
      sb += compare_region("w8 ycc 2vuy 709 2x lin", y8_dst->map, ref_y8, Y8_W, 0, 0, 64, 32, 2) > 0;
      sb += compare_region("w8 ycc yuvs 601 1:1 nn", y8_dst->map, ref_y8, Y8_W, 64, 0, 96, 16, 2) > 0;
      sb += compare_region("w8 ycc yuvf full 2x", y8_dst->map, ref_y8, Y8_W, 0, 32, 64, 64, 2) > 0;
      sb += compare_region("w8 gbgr422 raw 2x", y8_dst->map, ref_y8, Y8_W, 64, 32, 128, 64, 2) > 0;
      sb += compare_region("x420 709 10-bit", y9_dst->map, ref_y9, Y9_W, 96, 0, 128, 16, 2) > 0;
      sb += compare_region("w9 420v 709 2x lin", y9_dst->map, ref_y9, Y9_W, 0, 0, 64, 32, 2) > 0;
      sb += compare_region("w9 420f 601 1:1 nn", y9_dst->map, ref_y9, Y9_W, 64, 0, 96, 16, 2) > 0;
      sb += compare_region("w9 422v 601 2x lin", y9_dst->map, ref_y9, Y9_W, 0, 32, 64, 64, 2) > 0;
      sb += compare_region("w9 444v 709 2x staged", y9_dst->map, ref_y9, Y9_W, 64, 32, 128, 64, 2) > 0;
      if (sb)
         g_fail++;
   }
   if (!hw) {
      *offline_complete = true;
      return 0;
   }
   static const int regions[7][4] = { { 16, 16, 116, 66 }, { 100, 40, 180, 100 }, { 300, 20, 364, 84 },
                                      { 400, 20, 464, 84 }, { 20, 200, 84, 264 }, { 120, 200, 184, 264 },
                                      { 220, 200, 284, 264 } };
   for (int r = 0; r < 7; r++) {
      int n = 0, rb = 0;
      uint32_t g0 = 0, w0 = 0;
      for (int y = regions[r][1]; y < regions[r][3]; y++)
         for (int x = regions[r][0]; x < regions[r][2]; x++) {
            n++;
            if (!close_px(fb[y * W + x], ref[y * W + x], 2)) {
               if (!rb) { g0 = fb[y * W + x]; w0 = ref[y * W + x]; }
               rb++;
            }
         }
      printf("  draw %d: %d of %d wrong%s", r + 1, rb, n, rb ? "" : "\n");
      if (rb)
         printf(" (first: got 0x%08x want 0x%08x)\n", g0, w0);
   }
   int bad = 0;
   for (int y = 0; y < H; y++)
      for (int x = 0; x < W; x++) {
         uint32_t got = fb[y * W + x], want = ref[y * W + x];
         if (!close_px(got, want, 2)) {
            if (bad < 12)
               printf("  mismatch (%d,%d): got 0x%08x want 0x%08x\n", x, y, got, want);
            bad++;
         }
      }
   printf("%s: %d of %d pixels differ by more than 2\n", bad ? "FAIL" : "PASS", bad, W * H);
   FILE *f = fopen("mfws-test.bgra", "wb");
   if (f) {
      fwrite(fb, 4, W * H, f);
      fclose(f);
   }
   return (bad || g_fail) ? 1 : 0;
}
