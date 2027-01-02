/* Native cases called by crates/graphics-compiler/src/mfcs_test.rs.
 *
 *   test_mfcs <air-dir>        offline: translate + compile + encode every case
 *   test_mfcs --hw <air-dir>   on the Pi: run on V3D and check the results
 *
 * <air-dir> holds mfcs_kernels.air (tests/graphics/mfcs/mfcs_kernels.metal compiled
 * with `xcrun metal -c`) and, optionally, CoreImage's stitched kernels as
 * Apple's Metal front end produces them (ci_*.bc). The hand-written kernels
 * are checked against a CPU reference of the Metal semantics; the CoreImage
 * kernels are run and summarised (the plug-in level test compares those
 * against the host's GPU and CoreImage's software renderer). */
#include <math.h>
#include "mfcs/qcrp_pattern.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>


#include "air2nir.h"
#include "air_stitch.h"
#include "mfcs.h"
#include "mfv3d.h"

static struct mf_device g_tdev;   /* allocates the test's own BOs (same backend as mfcs) */
static int g_hw, g_fail, g_pass;

void *
pectin_mfcs_device(int hardware)
{
   g_hw = hardware;
   return &g_tdev;
}

#define CHECK(cond, ...)                                     \
   do {                                                      \
      if (!(cond)) {                                         \
         printf("FAIL %s:%d: ", __FILE__, __LINE__);         \
         printf(__VA_ARGS__);                                \
         printf("\n");                                       \
         g_fail++;                                           \
      }                                                      \
   } while (0)

static void *
read_file(const char *path, size_t *size)
{
   FILE *f = fopen(path, "rb");
   if (!f)
      return NULL;
   fseek(f, 0, SEEK_END);
   long n = ftell(f);
   fseek(f, 0, SEEK_SET);
   void *p = malloc((size_t)n);
   if (p && fread(p, 1, (size_t)n, f) != (size_t)n) {
      free(p);
      p = NULL;
   }
   fclose(f);
   *size = (size_t)n;
   return p;
}

/* MFCS_DUMP_DIR: V3D's output of a --hw case as <dir>/<sec>.<case>.<what> (raw bytes, as the GPU
 * wrote them), to study a difference to Apple's output offline */
static void
dump_v3d(const char *sec, const char *name, const char *what, const void *p, size_t n)
{
   const char *dd = getenv("MFCS_DUMP_DIR");
   if (!dd || !dd[0] || !p || !n)
      return;
   char dp[1400];
   snprintf(dp, sizeof(dp), "%s/%s.%s.%s", dd, sec, name, what);
   FILE *f = fopen(dp, "wb");
   if (f) {
      fwrite(p, 1, n, f);
      fclose(f);
   }
}

static unsigned
hexbytes(const char *h, uint8_t *out, unsigned max)
{
   unsigned n = 0;
   while (h[0] && h[1] && n < max) {
      unsigned v;
      if (sscanf(h, "%2x", &v) != 1)
         break;
      out[n++] = (uint8_t)v;
      h += 2;
   }
   return n;
}

struct qcrp_air { char name[96]; void *bc; size_t size; };

/* WindowServer's QuartzCore render pipelines through mfrp, as the plug-in runs them from the
 * AIR: DIR/qcrp/ holds tests/graphics/mfcs/qcrp_capture.m's replays - Core Animation's own draws on
 * the host Mac (vertex data, uniforms, samplers, viewport, scissor as Core Animation encoded them),
 * each pipeline specialised as the Pi's WindowServer specialises it (the Pi's logged constants
 * and colour state, tests/graphics/mfcs/qcrp_pi_constants.txt), and the rest of the Pi's fixed_frag
 * pipelines on recorded draws of the same vertex function. The unspecialised library AIR gets
 * the constants through mf_air_resolve_constants, the target and textures generated contents
 * (qcrp_pattern). Offline: every pipeline is made and its draw encoded; a pipeline mfrp refuses
 * is listed with the reason. With --hw the target is compared with Apple's GPU: 8-bit channels
 * within 3, half-float channels within 4e-3 + 4e-3 * |Apple| (both GPUs evaluate the half
 * precision shaders in their own order). */

static const struct qcrp_air *
qcrp_air(const char *dir, const char *name, struct qcrp_air *cache, int *ncache)
{
   for (int i = 0; i < *ncache; i++)
      if (!strcmp(cache[i].name, name))
         return &cache[i];
   if (*ncache >= 16)
      return NULL;
   char path[1200];
   snprintf(path, sizeof(path), "%s/qcrp/%s.bc", dir, name);
   struct qcrp_air *a = &cache[*ncache];
   a->bc = read_file(path, &a->size);
   if (!a->bc)
      return NULL;
   snprintf(a->name, sizeof(a->name), "%s", name);
   (*ncache)++;
   return a;
}

static float
qcrp_half(const uint8_t *p)
{
   _Float16 h;
   memcpy(&h, p, 2);
   return (float)h;
}

/* Core Animation's "Color" blend (fixed_frag_lph_cpf, fc_blend_function 56: SetLum and ClipColor
 * of the destination's luminance onto the source, both unpremultiplied with a 1e-4 floor), as its
 * specialised AIR computes it, but in double precision: the exact result the shader's half
 * arithmetic approximates. Inputs are the half values the shader reads. */
static void
qcrp_color_blend_exact(const double src[4], const double dst[4], double out[4])
{
   const double w[3] = { (double)(_Float16)0.3f, (double)(_Float16)0.59f, (double)(_Float16)0.11f };
   const double sa = src[3], da = dst[3], msa = fmax(sa, (double)(_Float16)1e-4f), mda = fmax(da, (double)(_Float16)1e-4f);
   double s[3], d[3], c[3];
   for (int i = 0; i < 3; i++) {
      s[i] = src[i] / msa;
      d[i] = dst[i] / mda;
   }
   const double ld = d[0] * w[0] + d[1] * w[1] + d[2] * w[2], ls = s[0] * w[0] + s[1] * w[1] + s[2] * w[2], dl = ld - ls;
   for (int i = 0; i < 3; i++)
      c[i] = s[i] + dl;
   const double l = c[0] * w[0] + c[1] * w[1] + c[2] * w[2];
   const double n = fmin(c[0], fmin(c[1], c[2])), x = fmax(c[0], fmax(c[1], c[2]));
   if (x > 1 || n < 0) {
      const double floor = (double)(_Float16)1e-4f;
      const double k = dl < 0 ? l / fmax(l - n, floor) : (1 - l) / fmax(x - l, floor);
      for (int i = 0; i < 3; i++)
         c[i] = k * (c[i] - l) + l;
   }
   for (int i = 0; i < 4; i++)
      out[i] = (1 - sa) * dst[i] + (1 - da) * src[i];
   for (int i = 0; i < 3; i++)
      out[i] += c[i] * (sa * da);
   out[3] = fmin(fmax(out[3] + sa * da, 0), 1);
}

static void
test_qc_render(const char *dir)
{
   char path[1200], err[512];
   size_t listn = 0;
   snprintf(path, sizeof(path), "%s/qcrp/cases.txt", dir);
   char *list = read_file(path, &listn);
   if (!list) {
      printf("  (skipping QuartzCore render pipelines: no %s)\n", path);
      return;
   }
   list = realloc(list, listn + 1);
   list[listn] = 0;
   static struct qcrp_air cache[16];
   int ncache = 0, ncases = 0, made = 0, same = 0, refused = 0, blank = 0;
   char *save = NULL;
   for (char *cn = strtok_r(list, "\n", &save); cn; cn = strtok_r(NULL, "\n", &save)) {
      if (!cn[0])
         continue;
      ncases++;
      snprintf(path, sizeof(path), "%s/qcrp/%s.txt", dir, cn);
      FILE *f = fopen(path, "r");
      CHECK(f, "%s: no %s", cn, path);
      if (!f)
         continue;
      struct mfrp_pipeline_desc d;
      memset(&d, 0, sizeof(d));
      d.rasterization_enabled = 1;
      d.sample_count = 1;
      static char vbase[96], fbase[96], vspec[96], fspec[96];
      static char names[2][80][64];
      static uint8_t bytes[2][80][16];
      struct mf_air_fc_value vals[2][80];
      int nv[2] = { 0, 0 };
      uint32_t tw = 0, th = 0, tpf = 0;
      struct mfrp_draw_state st;
      memset(&st, 0, sizeof(st));
      st.depth_compare = 7;
      struct mfrp_draw dr;
      memset(&dr, 0, sizeof(dr));
      struct mf_bo *bos[80];
      int nbo = 0;
      struct { unsigned slot, w, h, pf, type, depth; } tex[16];
      int ntex = 0, linear8 = 0, any_linear = 0, target_premul = 0;
      long changed = -1;
      char line[512], a[128], hx[64];
      unsigned i0, i1, i2, i3, i4, i5, i6, i7, i8;
      double vp[6];
      int bad_line = 0;
      while (fgets(line, sizeof(line), f)) {
         unsigned dt, idx;
         if ((line[0] == 'v' || line[0] == 'f') && line[1] == ' ') {
            if (sscanf(line + 2, "%95s %95s", line[0] == 'v' ? vbase : fbase, line[0] == 'v' ? vspec : fspec) != 2)
               bad_line = 1;
         } else if ((line[0] == 'v' || line[0] == 'f') && sscanf(line + 1, "const %63s %u %63s", a, &dt, hx) == 3) {
            const int s = line[0] == 'f';
            if (nv[s] < 80) {
               snprintf(names[s][nv[s]], 64, "%s", a);
               vals[s][nv[s]] = (struct mf_air_fc_value){ names[s][nv[s]], -1, dt, hexbytes(hx, bytes[s][nv[s]], 16), bytes[s][nv[s]] };
               nv[s]++;
            }
         } else if ((line[0] == 'v' || line[0] == 'f') && sscanf(line + 1, "iconst %u %u %63s", &idx, &dt, hx) == 3) {
            const int s = line[0] == 'f';
            if (nv[s] < 80) {
               vals[s][nv[s]] = (struct mf_air_fc_value){ NULL, (int)idx, dt, hexbytes(hx, bytes[s][nv[s]], 16), bytes[s][nv[s]] };
               nv[s]++;
            }
         } else if (sscanf(line, "color %u %u %u %u %u %u %u %u %u", &i0, &i1, &i2, &i3, &i4, &i5, &i6, &i7, &i8) == 9) {
            d.color[0] = (struct mfrp_color_desc){ .pixel_format = i0, .blend = (uint8_t)i1, .src_rgb = (uint8_t)i2,
                                                   .dst_rgb = (uint8_t)i3, .op_rgb = (uint8_t)i4, .src_a = (uint8_t)i5,
                                                   .dst_a = (uint8_t)i6, .op_a = (uint8_t)i7, .write_mask = (uint8_t)i8 };
         } else if (sscanf(line, "attr %u %u %u %u", &i0, &i1, &i2, &i3) == 4 && i0 < MFRP_MAX_ATTRS) {
            d.has_vertex_desc = 1;
            d.attr[i0] = (struct mfrp_vertex_attr){ (uint8_t)i1, (uint8_t)i3, i2 };
         } else if (sscanf(line, "layout %u %u %u %u", &i0, &i1, &i2, &i3) == 4 && i0 < MFCS_MAX_BUFFERS) {
            d.has_vertex_desc = 1;
            d.layout[i0] = (struct mfrp_vertex_layout){ i1, (uint8_t)i2, i3 };
         } else if (!strncmp(line, "target_premul", 13)) {
            target_premul = 1;
         } else if (sscanf(line, "target %u %u %u", &tw, &th, &tpf) == 3) {
         } else if (sscanf(line, "viewport %lf %lf %lf %lf %lf %lf", &vp[0], &vp[1], &vp[2], &vp[3], &vp[4], &vp[5]) == 6) {
            memcpy(st.viewport, vp, sizeof(vp));
         } else if (sscanf(line, "scissor %u %u %u %u", &i0, &i1, &i2, &i3) == 4) {
            st.has_scissor = 1;
            st.scissor[0] = i0; st.scissor[1] = i1; st.scissor[2] = i2; st.scissor[3] = i3;
         } else if (sscanf(line, "cull %u %u", &i0, &i1) == 2) {
            st.cull_mode = (uint8_t)i0;
            st.winding = (uint8_t)i1;
         } else if ((sscanf(line, "vbuf %u %u", &i0, &i1) == 2 || sscanf(line, "fbuf %u %u", &i0, &i1) == 2) &&
                    i0 < MFCS_MAX_BUFFERS && nbo < 80) {
            const int s = line[0] == 'f';
            snprintf(path, sizeof(path), "%s/qcrp/%s.%s%u", dir, cn, s ? "fb" : "vb", i0);
            size_t n = 0;
            uint8_t *b = read_file(path, &n);
            if (!b || n != i1) { bad_line = 1; free(b); break; }
            struct mf_bo *bo = mf_bo_create(&g_tdev, (uint32_t)((n + 255) & ~(size_t)255), "qcrp_buf");
            memcpy(bo->map, b, n);
            free(b);
            bos[nbo++] = bo;
            struct mfrp_stage_bindings *sb = s ? &st.fs : &st.vs;
            sb->buffers[i0] = (struct mfcs_buffer){ .handle = bo->handle, .va = bo->offset, .size = (uint32_t)n };
         } else if (sscanf(line, "ftex %u %u %u %u %u %u", &i0, &i1, &i2, &i3, &i4, &i5) == 6 && ntex < 16) {
            tex[ntex].slot = i0; tex[ntex].w = i1; tex[ntex].h = i2; tex[ntex].pf = i3; tex[ntex].type = i4; tex[ntex].depth = i5;
            ntex++;
            if (i3 == 70 || i3 == 71 || i3 == 80 || i3 == 81)   /* RGBA8 / BGRA8 unorm (and sRGB) */
               linear8 |= 1;
         } else if (sscanf(line, "fsamp %u %u %u %u %u %u %u %u", &i0, &i1, &i2, &i3, &i4, &i5, &i6, &i7) == 8 &&
                    i0 < MFCS_MAX_SAMPLERS) {
            if (sscanf(line, "fsamp %*u %*u %*u %*u %*u %*u %*u %*u %u", &i8) != 1)
               i8 = i5;   /* r address mode (recorded with 3D textures) */
            any_linear |= i1 == 1 || i2 == 1;
            st.fs.samplers[i0] = (struct mfcs_sampler){ .valid = 1, .min_linear = (uint8_t)(i1 == 1), .mag_linear = (uint8_t)(i2 == 1),
                                                       .addr_s = (uint8_t)i4, .addr_t = (uint8_t)i5, .normalized = (uint8_t)i6,
                                                       .border = (uint8_t)i7, .mip = (uint8_t)i3, .addr_r = (uint8_t)i8 };
         } else if (sscanf(line, "draw %u %u %u %u", &i0, &i1, &i2, &i3) == 4) {
            dr = (struct mfrp_draw){ .primitive = (uint8_t)i0, .vertex_start = i1, .vertex_count = i2, .instance_count = i3 };
         } else if (sscanf(line, "drawindexed %u %u %u %u", &i0, &i1, &i2, &i3) == 4 && nbo < 80) {
            snprintf(path, sizeof(path), "%s/qcrp/%s.ix", dir, cn);
            size_t n = 0;
            uint8_t *b = read_file(path, &n);
            if (!b) { bad_line = 1; break; }
            struct mf_bo *bo = mf_bo_create(&g_tdev, (uint32_t)((n + 255) & ~(size_t)255), "qcrp_ix");
            memcpy(bo->map, b, n);
            free(b);
            bos[nbo++] = bo;
            dr = (struct mfrp_draw){ .primitive = (uint8_t)i0, .vertex_count = i1, .instance_count = i3, .indexed = 1,
                                     .index_type = (uint8_t)(i2 == 1), .index = { .handle = bo->handle, .va = bo->offset } };
         } else if (sscanf(line, "changed %ld", &changed) == 1) {
         }
      }
      fclose(f);
      CHECK(!bad_line && tw && th && qcrp_bpp(tpf), "%s: incomplete replay description", cn);
      if (bad_line || !tw || !th || !qcrp_bpp(tpf)) {
         for (int i = 0; i < nbo; i++) mf_bo_destroy(&g_tdev, bos[i]);
         continue;
      }
      const struct qcrp_air *va = qcrp_air(dir, vbase, cache, &ncache), *fa = qcrp_air(dir, fbase, cache, &ncache);
      CHECK(va && fa, "%s: no AIR for %s / %s", cn, vbase, fbase);
      static struct mfcs_constants c[2];
      int ok = va && fa;
      for (int s = 0; s < 2 && ok; s++) {
         const struct qcrp_air *ar = s ? fa : va;
         if (mf_air_resolve_constants(ar->bc, ar->size, vals[s], nv[s], c[s].set, c[s].bytes, err, sizeof(err))) {
            CHECK(0, "%s %s constants: %s", cn, s ? "fragment" : "vertex", err);
            ok = 0;
         }
      }
      struct mfrp_pipeline *p = NULL;
      if (ok) {
         d.vs_bitcode = va->bc; d.vs_size = va->size; d.vs_name = vbase;
         d.vs_constants = (c[0].set[0] | c[0].set[1]) ? &c[0] : NULL;
         d.fs_bitcode = fa->bc; d.fs_size = fa->size; d.fs_name = fbase;
         d.fs_constants = (c[1].set[0] | c[1].set[1]) ? &c[1] : NULL;
         p = mfrp_pipeline_create(&d, err, sizeof(err));
         if (!p) {
            printf("  %s: not translated: %s\n", cn, err);
            refused++;
         }
      }
      struct mf_bo *texbo[16] = { 0 };
      for (int t = 0; p && t < ntex; t++) {
         /* 2D textures and 3D ones (Core Animation's colour cubes: depth slices one after the other) */
         const int is3d = tex[t].type == 7;
         if ((tex[t].type != 2 && !is3d) || tex[t].slot >= MFCS_MAX_TEXTURES) {
            snprintf(err, sizeof(err), "texture %u of type %u (%ux%ux%u)", tex[t].slot, tex[t].type, tex[t].w, tex[t].h, tex[t].depth);
            printf("  %s: not translated: %s\n", cn, err);
            refused++;
            mfrp_pipeline_destroy(p);
            p = NULL;
            break;
         }
         const uint32_t pitch = tex[t].w * qcrp_bpp(tex[t].pf), nd = is3d && tex[t].depth ? tex[t].depth : 1;
         texbo[t] = mf_bo_create(&g_tdev, (pitch * tex[t].h * nd + 255) & ~255u, "qcrp_tex");
         qcrp_pattern(texbo[t]->map, tex[t].w, tex[t].h * nd, pitch, tex[t].pf, tex[t].slot);
         st.fs.textures[tex[t].slot] = (struct mfcs_texture){ .handle = texbo[t]->handle, .va = texbo[t]->offset,
                                                             .width = tex[t].w, .height = tex[t].h, .pitch = pitch,
                                                             .pixel_format = tex[t].pf,
                                                             .kind = (uint8_t)(is3d ? MFCS_TEX_3D : MFCS_TEX_2D),
                                                             .layers = nd };
      }
      if (p) {
         made++;
         const uint32_t bpp = qcrp_bpp(tpf), pitch = tw * bpp;
         struct mf_bo *rt = mf_bo_create(&g_tdev, (pitch * th + 255) & ~255u, "qcrp_rt");
         if (target_premul)
            qcrp_pattern_premul(rt->map, tw, th, pitch, tpf, QCRP_TARGET_SLOT);
         else
            qcrp_pattern(rt->map, tw, th, pitch, tpf, QCRP_TARGET_SLOT);
         struct mfrp_pass_desc pd;
         memset(&pd, 0, sizeof(pd));
         pd.width = tw;
         pd.height = th;
         pd.color[0] = (struct mfrp_attachment){ .pixel_format = tpf, .handle = rt->handle, .va = rt->offset, .width = tw,
                                                 .height = th, .pitch = pitch, .load = 1, .store = 1 };
         st.pipeline = p;
         /* the plug-in asks first (WindowServer does not wait for a cold compile) */
         const int ready = mfrp_draw_ready(&st, err, sizeof(err));
         CHECK(ready >= 0, "%s: mfrp_draw_ready: %s", cn, err);
         struct mfrp_pass *ps = mfrp_pass_begin(&pd, err, sizeof(err));
         uint64_t us = 0;
         if (ps && !mfrp_draw(ps, &st, &dr, err, sizeof(err))) {
            mfrp_pass_abort(ps);
            ps = NULL;
         }
         const int good = ps && mfrp_pass_end(ps, &us, err, sizeof(err));
         CHECK(good, "%s: draw: %s", cn, err);
         if (good)
            CHECK(mfrp_draw_ready(&st, err, sizeof(err)) == 1, "%s: variant not ready after its draw (%s)", cn, err);
         if (good && g_hw) {
            snprintf(path, sizeof(path), "%s/qcrp/%s.ref", dir, cn);
            size_t rl = 0;
            uint8_t *ref = read_file(path, &rl);
            dump_v3d("qcrp", cn, "out", rt->map, (size_t)pitch * th);
            unsigned nc;
            const unsigned cb = qcrp_format(tpf, &nc);
            long bad = 0, closer = 0;
            double worst = 0;
            /* For extended-range Color blends with a constant source, compare both GPUs to the exact
             * blend. Allow only the reference error plus the normal tolerance. */
            int color_oracle = 0;
            double osrc[4] = { 0 };
            for (int i = 0; i < nv[1]; i++)
               if (vals[1][i].name && !strcmp(vals[1][i].name, "fc_blend_function") && bytes[1][i][0] == 56 && ntex == 0 &&
                   d.attr[3].format == 27 && cb == 2 && nc == 4)
                  color_oracle = 1;
            if (color_oracle) {
               const struct mfrp_vertex_attr *ca = &d.attr[3];
               const uint32_t stride = d.layout[ca->buffer].stride;
               snprintf(path, sizeof(path), "%s/qcrp/%s.vb%u", dir, cn, ca->buffer);
               size_t vn = 0;
               uint8_t *vb = read_file(path, &vn);
               color_oracle = vb && stride && vn >= stride && ca->offset + 8 <= stride;
               for (size_t v = 0; color_oracle && v + stride <= vn; v += stride)
                  color_oracle = !memcmp(vb + v + ca->offset, vb + ca->offset, 8);
               for (int i = 0; color_oracle && i < 4; i++)
                  osrc[i] = qcrp_half(vb + ca->offset + 2 * i);
               free(vb);
            }
            /* the destination as the pattern made it, before the draw */
            uint8_t *before = color_oracle ? malloc((size_t)pitch * th) : NULL;
            if (before && target_premul)
               qcrp_pattern_premul(before, tw, th, pitch, tpf, QCRP_TARGET_SLOT);
            else if (before)
               qcrp_pattern(before, tw, th, pitch, tpf, QCRP_TARGET_SLOT);
            for (uint32_t y = 0; ref && rl == (size_t)pitch * th && y < th; y++) {
               for (uint32_t x = 0; x < tw; x++) {
                  int extended = 0;
                  double exact[4] = { 0 };
                  if (color_oracle && before) {
                     double dst[4];
                     for (int i = 0; i < 4; i++)
                        dst[i] = qcrp_half(before + (size_t)y * pitch + (x * 4 + i) * 2);
                     for (int i = 0; i < 3; i++) {
                        const double u = dst[i] / fmax(dst[3], (double)(_Float16)1e-4f);
                        extended |= u < 0 || u > 1;
                     }
                     qcrp_color_blend_exact(osrc, dst, exact);
                  }
                  for (unsigned k = 0; k < nc; k++) {
                     const size_t o = (size_t)y * pitch + (x * nc + k) * cb;
                     const uint8_t *g = (const uint8_t *)rt->map + o, *r = ref + o;
                     double e, tol;
                     if (cb == 1) {
                        e = abs((int)*g - (int)*r);
                        tol = 3;
                     } else {
                        const float gv = cb == 2 ? qcrp_half(g) : *(const float *)(const void *)g;
                        const float rv = cb == 2 ? qcrp_half(r) : *(const float *)(const void *)r;
                        if (gv != gv && rv != rv)
                           continue;
                        e = fabs((double)gv - (double)rv);
                        if (e != e)
                           e = 1e30;
                        tol = 4e-3 + 4e-3 * fabs((double)rv);
                        /* Bilinear weight rounding affects both the image and mask. Apply the 8-bit tolerance
                         * to filtered 8-bit sources even when the target is half precision. */
                        if (linear8 && any_linear && tol < 3.0 / 255)
                           tol = 3.0 / 255;
                        /* the "Color" blend's extended-range rule above: V3D no further from the
                         * exact result than Apple */
                        if (extended && e > tol && fabs((double)gv - exact[k]) <= fabs((double)rv - exact[k]) + tol) {
                           closer++;
                           continue;
                        }
                        e /= tol / 4e-3;   /* in units of the tolerance at 0 */
                        tol = 4e-3;
                     }
                     if (e > worst)
                        worst = e;
                     if (e > tol && bad++ < 3)
                        printf("  %s (%u,%u).%u: V3D %s, Apple %s\n", cn, x, y, k,
                               cb == 1 ? (snprintf(a, 32, "%u", *g), a) : (snprintf(a, 32, "%g", cb == 2 ? qcrp_half(g) : *(const float *)(const void *)g), a),
                               cb == 1 ? (snprintf(hx, 32, "%u", *r), hx) : (snprintf(hx, 32, "%g", cb == 2 ? qcrp_half(r) : *(const float *)(const void *)r), hx));
                  }
               }
            }
            free(before);
            if (closer)
               printf("  %s: %ld extended-range channels differ from Apple's GPU with V3D the closer to the exact result\n", cn, closer);
            CHECK(ref && rl == (size_t)pitch * th && !bad, "%s: %ld channels differ from Apple's GPU (worst %g)", cn, bad, worst);
            if (ref && rl == (size_t)pitch * th && !bad) {
               printf("  %s: matches Apple's GPU (worst %g%s)\n", cn, worst, changed == 0 ? "; the draw changes no pixel" : "");
               same++;
               g_pass++;
            }
            free(ref);
         }
         if (changed == 0)
            blank++;
         mf_bo_destroy(&g_tdev, rt);
         mfrp_pipeline_destroy(p);
      }
      for (int t = 0; t < 16; t++)
         if (texbo[t])
            mf_bo_destroy(&g_tdev, texbo[t]);
      for (int i = 0; i < nbo; i++)
         mf_bo_destroy(&g_tdev, bos[i]);
   }
   for (int i = 0; i < ncache; i++)
      free(cache[i].bc);
   free(list);
   printf("  QuartzCore render pipelines: %d of %d made and drawn (%d draw no pixel on Apple's GPU either), %d not translated%s\n",
          made, ncases, blank, refused, g_hw ? "" : " (their output is compared with --hw)");
   if (g_hw && same == made)
      printf("  QuartzCore render pipelines: all %d drawn match Apple's GPU\n", same);
}

void
pectin_mfcs_render_cases(const char *dir, int *passed, int *failed)
{
   test_qc_render(dir);
   *passed = g_pass;
   *failed = g_fail;
   fflush(stdout);
}
