/* UBO 1 and the adapter for the client-owned draw data in mfws.h. */
#ifndef PECTIN_PARAMS_H
#define PECTIN_PARAMS_H
#include "stage.h"

#define PARAM_STRIDE 1024u
#define KEY_CPROG(k, s) ((unsigned)(((k) >> ((s) ? 52 : 47)) & 31u))
/* Per-draw parameter block (UBO 1, PARAM_STRIDE bytes per draw).
 * Texture t's memory is UBO 2+t. */
struct tex_params {
   float sx, sy, fw, fh;
   int32_t w, h, pitch;
   int32_t last2;             /* 2-plane Y'CbCr: the row offset of the last two words that hold luma */
};
/* The next smaller mip level of a texture. */
struct level_params {
   int32_t w, h, pitch, offset; /* offset: bytes after the level that tex_params describes */
};
struct draw_params {
   struct tex_params tex[2];
   int32_t blend[8];          /* Metal src rgb, dst rgb, op rgb, src a, dst a, op a, write mask (R8 G4 B2 A1) */
   float vcm[20], vcm_p[2];   /* op BVC / VCM */
   int32_t vcm_ok, pad0;
   float bvcm[20], bvcm_p[2]; /* blend VCM */
   int32_t bvcm_ok, pad1;
   float tf[12];              /* texture function */
   float st[2][12];           /* MFWS_IN_RRG / RSD per stage */
   float glass[3];
   int32_t glass_ok;
   float blur_crop[4];  /* pixel origin and inverse extent of tiled source */
   float blur_off[16];        /* MFWS_OP_BLUR: up to 8 (du, dv) tap offsets */
   float blur_w[8];           /* MFWS_OP_BLUR: per-tap weights */
   float blur_edr;            /* MFWS_OP_BLUR / CS_BLUR: RGB EDR scale */
   int32_t cs_outside;        /* MFWS_OP_CS_BLUR: outside != 0 */
   int32_t cs_n;              /* MFWS_OP_CS_CAP_DS / CS_BLUR: loop trip count */
   float cs_inv_n2;           /* MFWS_OP_CS_BLUR: 1 / (n*n) or 1 / (m*m) */
   int32_t alpha_off[2];      /* MFWS_FMT_XR10_2P / YCC_2P: plane-1 byte offset in UBO 2+t */
   int32_t alpha_pitch[2];    /* MFWS_FMT_XR10_2P / YCC_2P: plane-1 row pitch in bytes */
   float vb[14];              /* MFWS_OP_VBLUR: VariableBlurUniforms */
   float vb_edr;              /* MFWS_OP_VBLUR: edr_scale */
   float pad_vb;
   float hk[28];              /* MFWS_OP_SDF_DKF / SDF_RIM parameters */
   float sdf_k;               /* MFWS_BLEND_SDFU smoothing width */
   float next_mix[2];         /* how much of the next mip level to take */
   float pad_sdf;
   float copy_rc[4];          /* MFWS_OP_COPY_CLAMP: inclusive clamp rect (x0, y0, x1, y1) */
   float glass_cm[12];        /* MFWS_OP_GLASS_TEX: face_cm0..2 (3x4 rows) */
   float glass_op, glass_mlc; /* MFWS_OP_GLASS_TEX: face_opacity, max_luma_complement */
   int32_t glass_cm_ok, pad_gcm;
   float ycc[2][12];          /* MFWS_FMT_YCC422* / YCC_2P: per texture 3x4 map (Y', Cb, Cr, 1) -> RGB, rows R, G, B */
   float ycc2p[2][4];         /* MFWS_FMT_YCC_2P: c_width / width, c_height / height, c_width - 1, c_height - 1 */
   struct level_params next[2];
};
#define POFF(f) ((int)offsetof(struct draw_params, f))
/* The colour program of texture t: one more block of PARAM_STRIDE bytes per textured stage that has one */
#define CPROG_BYTES (MFWS_CPROG_OPS * 7 * 16)
_Static_assert(CPROG_BYTES <= PARAM_STRIDE, "PARAM_STRIDE too small for a colour program");
_Static_assert(sizeof(struct draw_params) <= PARAM_STRIDE, "PARAM_STRIDE too small");

#ifdef PECTIN_COMPOSITOR_COMPARISON
/* Only pass initialized scalar inputs. The arrays may contain unused slots.
 * Rust borrows their storage as opaque words for the duration of this call. */
struct pectin_param_texture {
   int format, normalized;
   uint32_t width, height, pitch, alpha_off, alpha_pitch, c_width, c_height;
   float next_mix;
   uint32_t next[4];
   const float *ycc; /* the inline matrix is present for every bound texture */
   const float *program;
};

struct pectin_param_input {
   int op, texfn, sb;
   uint32_t mask;
   int glass_ok, glass_cm_ok, vcm_ok, bvcm_ok, taps, edge;
   const uint8_t *blend_state;
   const float (*st)[12];
   const float *glass, *glass_cm, *glass_op, *glass_mlc, *tf, *vcm, *vcm_p, *bvcm, *bvcm_p;
   const float *blur_off, *blur_w, *blur_edr, *vb, *vb_edr, *hk, *sdf_k, *copy_rc;
   struct pectin_param_texture tex[2];
};
#endif

#define DRAW_WORDS(field, words) \
   _Static_assert(sizeof(((struct mfws_draw *)0)->field) == (words) * sizeof(float), #field)
DRAW_WORDS(st, 24);
DRAW_WORDS(glass, 3);
DRAW_WORDS(glass_cm, 12);
DRAW_WORDS(tf, 12);
DRAW_WORDS(vcm, 20);
DRAW_WORDS(vcm_p, 2);
DRAW_WORDS(bvcm, 20);
DRAW_WORDS(bvcm_p, 2);
DRAW_WORDS(blur_off, 16);
DRAW_WORDS(blur_w, 8);
DRAW_WORDS(vb, 14);
DRAW_WORDS(hk, 28);
DRAW_WORDS(copy_rc, 4);
#undef DRAW_WORDS
_Static_assert(sizeof(((struct mfws_draw *)0)->blend_state) == 6, "blend_state");
_Static_assert(sizeof(((struct mfws_surface *)0)->ycc) == 12 * sizeof(float), "ycc");
_Static_assert(MFWS_CPROG_FLOATS * sizeof(float) == CPROG_BYTES, "cparams");

#define PARAM_OFFSET(type, field, value) _Static_assert(offsetof(struct type, field) == value, #type "." #field)
_Static_assert(sizeof(struct mfws_tint) == 44 && _Alignof(struct mfws_tint) == 4 && MFWS_CP_TONE == 31,
               "display color program");
PARAM_OFFSET(mfws_tint, matrix, 0);
PARAM_OFFSET(mfws_tint, contrast, 36);
PARAM_OFFSET(mfws_tint, inverted, 40);
_Static_assert(sizeof(struct tex_params) == 32 && _Alignof(struct tex_params) == 4, "tex_params");
PARAM_OFFSET(tex_params, sx, 0);
PARAM_OFFSET(tex_params, sy, 4);
PARAM_OFFSET(tex_params, fw, 8);
PARAM_OFFSET(tex_params, fh, 12);
PARAM_OFFSET(tex_params, w, 16);
PARAM_OFFSET(tex_params, h, 20);
PARAM_OFFSET(tex_params, pitch, 24);
PARAM_OFFSET(tex_params, last2, 28);
_Static_assert(sizeof(struct level_params) == 16 && _Alignof(struct level_params) == 4, "level_params");
PARAM_OFFSET(level_params, w, 0);
PARAM_OFFSET(level_params, h, 4);
PARAM_OFFSET(level_params, pitch, 8);
PARAM_OFFSET(level_params, offset, 12);
_Static_assert(sizeof(struct draw_params) == 1024 && _Alignof(struct draw_params) == 4, "draw_params");
PARAM_OFFSET(draw_params, tex, 0);
PARAM_OFFSET(draw_params, blend, 64);
PARAM_OFFSET(draw_params, vcm, 96);
PARAM_OFFSET(draw_params, vcm_p, 176);
PARAM_OFFSET(draw_params, vcm_ok, 184);
PARAM_OFFSET(draw_params, pad0, 188);
PARAM_OFFSET(draw_params, bvcm, 192);
PARAM_OFFSET(draw_params, bvcm_p, 272);
PARAM_OFFSET(draw_params, bvcm_ok, 280);
PARAM_OFFSET(draw_params, pad1, 284);
PARAM_OFFSET(draw_params, tf, 288);
PARAM_OFFSET(draw_params, st, 336);
PARAM_OFFSET(draw_params, glass, 432);
PARAM_OFFSET(draw_params, glass_ok, 444);
PARAM_OFFSET(draw_params, blur_crop, 448);
PARAM_OFFSET(draw_params, blur_off, 464);
PARAM_OFFSET(draw_params, blur_w, 528);
PARAM_OFFSET(draw_params, blur_edr, 560);
PARAM_OFFSET(draw_params, cs_outside, 564);
PARAM_OFFSET(draw_params, cs_n, 568);
PARAM_OFFSET(draw_params, cs_inv_n2, 572);
PARAM_OFFSET(draw_params, alpha_off, 576);
PARAM_OFFSET(draw_params, alpha_pitch, 584);
PARAM_OFFSET(draw_params, vb, 592);
PARAM_OFFSET(draw_params, vb_edr, 648);
PARAM_OFFSET(draw_params, pad_vb, 652);
PARAM_OFFSET(draw_params, hk, 656);
PARAM_OFFSET(draw_params, sdf_k, 768);
PARAM_OFFSET(draw_params, next_mix, 772);
PARAM_OFFSET(draw_params, pad_sdf, 780);
PARAM_OFFSET(draw_params, copy_rc, 784);
PARAM_OFFSET(draw_params, glass_cm, 800);
PARAM_OFFSET(draw_params, glass_op, 848);
PARAM_OFFSET(draw_params, glass_mlc, 852);
PARAM_OFFSET(draw_params, glass_cm_ok, 856);
PARAM_OFFSET(draw_params, pad_gcm, 860);
PARAM_OFFSET(draw_params, ycc, 864);
PARAM_OFFSET(draw_params, ycc2p, 960);
PARAM_OFFSET(draw_params, next, 992);
_Static_assert(PARAM_STRIDE == 1024 && CPROG_BYTES == 672 && SB_VCM == 5, "parameter ABI");
#ifdef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct pectin_param_texture) == 72 && _Alignof(struct pectin_param_texture) == 8, "pectin_param_texture");
PARAM_OFFSET(pectin_param_texture, format, 0);
PARAM_OFFSET(pectin_param_texture, normalized, 4);
PARAM_OFFSET(pectin_param_texture, width, 8);
PARAM_OFFSET(pectin_param_texture, height, 12);
PARAM_OFFSET(pectin_param_texture, pitch, 16);
PARAM_OFFSET(pectin_param_texture, alpha_off, 20);
PARAM_OFFSET(pectin_param_texture, alpha_pitch, 24);
PARAM_OFFSET(pectin_param_texture, c_width, 28);
PARAM_OFFSET(pectin_param_texture, c_height, 32);
PARAM_OFFSET(pectin_param_texture, next_mix, 36);
PARAM_OFFSET(pectin_param_texture, next, 40);
PARAM_OFFSET(pectin_param_texture, ycc, 56);
PARAM_OFFSET(pectin_param_texture, program, 64);
_Static_assert(sizeof(struct pectin_param_input) == 336 && _Alignof(struct pectin_param_input) == 8, "pectin_param_input");
PARAM_OFFSET(pectin_param_input, op, 0);
PARAM_OFFSET(pectin_param_input, texfn, 4);
PARAM_OFFSET(pectin_param_input, sb, 8);
PARAM_OFFSET(pectin_param_input, mask, 12);
PARAM_OFFSET(pectin_param_input, glass_ok, 16);
PARAM_OFFSET(pectin_param_input, glass_cm_ok, 20);
PARAM_OFFSET(pectin_param_input, vcm_ok, 24);
PARAM_OFFSET(pectin_param_input, bvcm_ok, 28);
PARAM_OFFSET(pectin_param_input, taps, 32);
PARAM_OFFSET(pectin_param_input, edge, 36);
PARAM_OFFSET(pectin_param_input, blend_state, 40);
PARAM_OFFSET(pectin_param_input, st, 48);
PARAM_OFFSET(pectin_param_input, glass, 56);
PARAM_OFFSET(pectin_param_input, glass_cm, 64);
PARAM_OFFSET(pectin_param_input, glass_op, 72);
PARAM_OFFSET(pectin_param_input, glass_mlc, 80);
PARAM_OFFSET(pectin_param_input, tf, 88);
PARAM_OFFSET(pectin_param_input, vcm, 96);
PARAM_OFFSET(pectin_param_input, vcm_p, 104);
PARAM_OFFSET(pectin_param_input, bvcm, 112);
PARAM_OFFSET(pectin_param_input, bvcm_p, 120);
PARAM_OFFSET(pectin_param_input, blur_off, 128);
PARAM_OFFSET(pectin_param_input, blur_w, 136);
PARAM_OFFSET(pectin_param_input, blur_edr, 144);
PARAM_OFFSET(pectin_param_input, vb, 152);
PARAM_OFFSET(pectin_param_input, vb_edr, 160);
PARAM_OFFSET(pectin_param_input, hk, 168);
PARAM_OFFSET(pectin_param_input, sdf_k, 176);
PARAM_OFFSET(pectin_param_input, copy_rc, 184);
PARAM_OFFSET(pectin_param_input, tex, 192);

static inline struct pectin_param_input
parameter_fields(const struct mfws_draw *d, const struct stage_draw *n, uint64_t cp_key,
                 int sb, uint32_t mask, const uint32_t pitch[2],
                 const uint32_t alpha_off[2], const uint32_t alpha_pitch[2])
{
   struct pectin_param_input in = {
      .op = n->op, .texfn = d->texfn, .sb = sb, .mask = mask,
      .glass_ok = d->glass_ok,
      .glass_cm_ok = n->op == MFWS_OP_GLASS_TEX ? d->glass_cm_ok : 0,
      .vcm_ok = n->op == MFWS_OP_BVC || n->op == MFWS_OP_VCM ? d->vcm_ok : 0,
      .bvcm_ok = sb == SB_VCM ? d->bvcm_ok : 0,
      .taps = n->op == MFWS_OP_BLUR || n->op == MFWS_OP_CS_BLUR ? d->blur_taps : 0,
      .edge = n->op == MFWS_OP_CS_CAP_DS || n->op == MFWS_OP_CS_BLUR ? d->copy_edge : 0,
      .blend_state = d->blend_state, .st = d->st, .glass = d->glass, .glass_cm = d->glass_cm,
      .glass_op = &d->glass_op, .glass_mlc = &d->glass_mlc, .tf = d->tf,
      .vcm = d->vcm, .vcm_p = d->vcm_p, .bvcm = d->bvcm, .bvcm_p = d->bvcm_p,
      .blur_off = d->blur_off, .blur_w = d->blur_w, .blur_edr = &d->blur_edr,
      .vb = d->vb, .vb_edr = &d->vb_edr, .hk = d->hk, .sdf_k = &d->sdf_k, .copy_rc = d->copy_rc,
   };
   for (int t = 0; t < n->ntex; ++t) {
      if (!n->used[t])
         continue;
      const struct mfws_surface *s = &d->tex[t];
      struct pectin_param_texture *tex = &in.tex[t];
      *tex = (struct pectin_param_texture){
         .format = n->fmt[t], .normalized = s->normalized,
         .width = s->width, .height = s->height, .pitch = pitch[t],
         .alpha_off = alpha_off[t], .alpha_pitch = alpha_pitch[t],
         .next_mix = s->next_mix, .ycc = s->ycc,
         .program = KEY_CPROG(cp_key, t) ? s->cparams : NULL,
      };
      if (mfws_fmt_ycc_planes(n->fmt[t])) {
         tex->c_width = s->c_width;
         tex->c_height = s->c_height;
      }
      if (s->next_mix > 0.0f) {
         tex->next[0] = s->next_width;
         tex->next[1] = s->next_height;
         tex->next[2] = s->next_pitch;
         tex->next[3] = s->next_offset;
      }
   }
   return in;
}

void pectin_write_params(struct draw_params *out, uint32_t bytes, const struct pectin_param_input *in);
void pectin_blur_crop(struct draw_params *out, uint32_t x, uint32_t y, uint32_t width, uint32_t height);

static inline void
write_params(struct draw_params *out, uint32_t bytes, const struct mfws_draw *d, const struct stage_draw *n,
             uint64_t cp_key, int sb, uint32_t mask, const uint32_t pitch[2],
             const uint32_t alpha_off[2], const uint32_t alpha_pitch[2])
{
   const struct pectin_param_input in = parameter_fields(d, n, cp_key, sb, mask, pitch, alpha_off, alpha_pitch);
   pectin_write_params(out, bytes, &in);
}
#endif
#undef PARAM_OFFSET
#endif
