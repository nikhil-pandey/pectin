/* Private Mesa adapter for the Rust fragment builders. Included by mfws.c
 * after draw_params and ubo_load. Supply the inline functions here so the
 * standalone compositor archive has no link-time dependency on Mesa. */
#ifndef PECTIN_COLOR_NIR_H
#define PECTIN_COLOR_NIR_H

static nir_def *
color_param(nir_builder *b, unsigned n, unsigned offset)
{
   if (n == 0 || n > 4)
      abort();
   return ubo_load(b, n, 1, nir_imm_int(b, (int)offset));
}

/* Mesa assertions are disabled in the driver. Keep the swizzles in bounds. */
static nir_def *
color_channel(nir_builder *b, nir_def *v, unsigned i)
{
   if (i >= v->num_components)
      abort();
   return nir_channel(b, v, i);
}

static nir_def *
color_channels(nir_builder *b, nir_def *v, unsigned mask)
{
   if (!mask || (mask >> v->num_components))
      abort();
   return nir_channels(b, v, mask);
}

/* Mesa owns texture instruction storage and the Broadcom tile-buffer intrinsic. */
static nir_def *
color_texture_load(nir_builder *b, unsigned slot, unsigned n, nir_def *offset)
{
   if (slot > 1 || n == 0 || n > 4 || offset->num_components != 1)
      abort();
   return ubo_load(b, n, 2 + slot, offset);
}

static nir_def *
color_texture_txl(nir_builder *b, nir_def *xy)
{
   if (xy->num_components != 2)
      abort();
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
   if (!t)
      abort();
   t->op = nir_texop_txl;
   t->sampler_dim = GLSL_SAMPLER_DIM_2D;
   t->coord_components = 2;
   t->dest_type = nir_type_float32;
   t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, xy);
   t->src[1] = nir_tex_src_for_ssa(nir_tex_src_lod, nir_imm_float(b, 0));
   nir_def_init(&t->instr, &t->def, 4, 32);
   nir_builder_instr_insert(b, &t->instr);
   return &t->def;
}

static nir_def *
color_tlb_color(nir_builder *b, unsigned target, unsigned component)
{
   if (target > 1 || component > 3)
      abort();
   return nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, (int)target), .base = 0, .component = component);
}

static void
color_demote_if(nir_builder *b, nir_def *predicate)
{
   if (predicate->bit_size != 1 || predicate->num_components != 1)
      abort();
   nir_demote_if(b, predicate);
}

/* Type-check the signatures in color_nir.rs against Mesa's nir_builder.h
 * and generated nir_builder_opcodes.h when populating the table. */
#define COLOR_BUILDERS(X)                                                       \
   X(0, color_param, unsigned, unsigned)                                        \
   X(1, color_channel, nir_def *, unsigned)                                     \
   X(2, color_channels, nir_def *, unsigned)                                    \
   X(3, nir_imm_float, float)                                                   \
   X(4, nir_imm_vec3, float, float, float)                                      \
   X(5, nir_vec3, nir_def *, nir_def *, nir_def *)                              \
   X(6, nir_vec4, nir_def *, nir_def *, nir_def *, nir_def *)                   \
   X(7, nir_fabs, nir_def *)                                                    \
   X(8, nir_fneg, nir_def *)                                                    \
   X(9, nir_fsat, nir_def *)                                                    \
   X(10, nir_frcp, nir_def *)                                                   \
   X(11, nir_fsqrt, nir_def *)                                                  \
   X(12, nir_flog2, nir_def *)                                                  \
   X(13, nir_fexp2, nir_def *)                                                  \
   X(14, nir_fpow, nir_def *, nir_def *)                                        \
   X(15, nir_fmin, nir_def *, nir_def *)                                        \
   X(16, nir_fmax, nir_def *, nir_def *)                                        \
   X(17, nir_fmul, nir_def *, nir_def *)                                        \
   X(18, nir_fdiv, nir_def *, nir_def *)                                        \
   X(19, nir_fadd, nir_def *, nir_def *)                                        \
   X(20, nir_fsub, nir_def *, nir_def *)                                        \
   X(21, nir_fdot3, nir_def *, nir_def *)                                       \
   X(22, nir_flrp, nir_def *, nir_def *, nir_def *)                             \
   X(23, nir_fadd_imm, nir_def *, double)                                       \
   X(24, nir_fmul_imm, nir_def *, double)                                       \
   X(25, nir_flt, nir_def *, nir_def *)                                         \
   X(26, nir_flt_imm, nir_def *, double)                                        \
   X(27, nir_fgt_imm, nir_def *, double)                                        \
   X(28, nir_fge_imm, nir_def *, double)                                        \
   X(29, nir_feq_imm, nir_def *, double)                                        \
   X(30, nir_ieq_imm, nir_def *, uint64_t)                                      \
   X(31, nir_ine_imm, nir_def *, uint64_t)                                      \
   X(32, nir_iand, nir_def *, nir_def *)                                        \
   X(33, nir_bcsel, nir_def *, nir_def *, nir_def *)                            \
   X(34, nir_pack_half_2x16, nir_def *)                                         \
   X(35, nir_pack_half_2x16_split, nir_def *, nir_def *)                        \
   X(36, nir_unpack_half_2x16, nir_def *)                                       \
   X(37, nir_imm_int, int)                                                      \
   X(38, nir_imm_vec4, float, float, float, float)                              \
   X(39, nir_vec2, nir_def *, nir_def *)                                        \
   X(40, nir_f2i32, nir_def *)                                                  \
   X(41, nir_i2f32, nir_def *)                                                  \
   X(42, nir_u2f32, nir_def *)                                                  \
   X(43, nir_ffloor, nir_def *)                                                 \
   X(44, nir_fdot4, nir_def *, nir_def *)                                       \
   X(45, nir_iadd, nir_def *, nir_def *)                                        \
   X(46, nir_isub, nir_def *, nir_def *)                                        \
   X(47, nir_imul, nir_def *, nir_def *)                                        \
   X(48, nir_imin, nir_def *, nir_def *)                                        \
   X(49, nir_imax, nir_def *, nir_def *)                                        \
   X(50, nir_umin, nir_def *, nir_def *)                                        \
   X(51, nir_iadd_imm, nir_def *, uint64_t)                                     \
   X(52, nir_iand_imm, nir_def *, uint64_t)                                     \
   X(53, nir_ishl_imm, nir_def *, unsigned)                                     \
   X(54, nir_ushr_imm, nir_def *, unsigned)                                     \
   X(55, nir_ushr, nir_def *, nir_def *)                                        \
   X(56, nir_ult, nir_def *, nir_def *)                                         \
   X(57, nir_ilt_imm, nir_def *, uint64_t)                                      \
   X(58, nir_ige, nir_def *, nir_def *)                                         \
   X(59, nir_ior, nir_def *, nir_def *)                                         \
   X(60, nir_unpack_unorm_4x8, nir_def *)                                       \
   X(61, color_texture_load, unsigned, unsigned, nir_def *)                     \
   X(62, color_texture_txl, nir_def *)                                          \
   X(63, color_tlb_color, unsigned, unsigned)                                   \
   X(64, nir_fge, nir_def *, nir_def *)                                         \
   X(65, nir_fneu, nir_def *, nir_def *)                                        \
   X(66, nir_ddx, nir_def *)                                                    \
   X(67, nir_ddy, nir_def *)

struct pectin_color_ops {
#define FIELD(i, fn, ...) nir_def *(*fn)(nir_builder *, __VA_ARGS__);
   COLOR_BUILDERS(FIELD)
#undef FIELD
   void (*demote_if)(nir_builder *, nir_def *);
   uint32_t blend, bvcm, bvcm_ok, sdf_k, tf, hk;
   uint32_t tex, alpha_off, alpha_pitch, ycc, ycc2p, next, next_mix, blur_crop;
   uint32_t st, vcm, vcm_ok, param_stride;
};

#define CHECK(i, fn, ...) _Static_assert(offsetof(struct pectin_color_ops, fn) == (i) * 8, #fn);
COLOR_BUILDERS(CHECK)
#undef CHECK
#define OFFSET(name, offset) _Static_assert(offsetof(struct pectin_color_ops, name) == offset, #name)
OFFSET(demote_if, 544);
OFFSET(blend, 552);
OFFSET(bvcm, 556);
OFFSET(bvcm_ok, 560);
OFFSET(sdf_k, 564);
OFFSET(tf, 568);
OFFSET(hk, 572);
OFFSET(tex, 576);
OFFSET(alpha_off, 580);
OFFSET(alpha_pitch, 584);
OFFSET(ycc, 588);
OFFSET(ycc2p, 592);
OFFSET(next, 596);
OFFSET(next_mix, 600);
OFFSET(blur_crop, 604);
OFFSET(st, 608);
OFFSET(vcm, 612);
OFFSET(vcm_ok, 616);
OFFSET(param_stride, 620);
#undef OFFSET
_Static_assert(sizeof(struct pectin_color_ops) == 624 && _Alignof(struct pectin_color_ops) == 8, "color ops");

static const struct pectin_color_ops color_ops = {
#define CALLBACK(i, fn, ...) .fn = fn,
   COLOR_BUILDERS(CALLBACK)
#undef CALLBACK
   .demote_if = color_demote_if,
   .blend = POFF(blend), .bvcm = POFF(bvcm), .bvcm_ok = POFF(bvcm_ok),
   .sdf_k = POFF(sdf_k), .tf = POFF(tf), .hk = POFF(hk),
   .tex = POFF(tex), .alpha_off = POFF(alpha_off), .alpha_pitch = POFF(alpha_pitch),
   .ycc = POFF(ycc), .ycc2p = POFF(ycc2p), .next = POFF(next),
   .next_mix = POFF(next_mix), .blur_crop = POFF(blur_crop),
   .st = POFF(st), .vcm = POFF(vcm), .vcm_ok = POFF(vcm_ok), .param_stride = PARAM_STRIDE,
};
#undef COLOR_BUILDERS

struct pectin_color_builder {
   nir_builder *nir;
   const struct pectin_color_ops *ops;
};
_Static_assert(sizeof(struct pectin_color_builder) == 16 && _Alignof(struct pectin_color_builder) == 8 &&
               offsetof(struct pectin_color_builder, nir) == 0 && offsetof(struct pectin_color_builder, ops) == 8,
               "color builder");
_Static_assert(MFWS_CPROG_OPS == 6, "color program length");
_Static_assert(MFWS_TF_LUMC == 1 && MFWS_TF_CM3 == 2 && MFWS_TF_SDRN == 3 && MFWS_TF_MIX == 4 &&
               MFWS_TF_GAIN == 5 && MFWS_TF_CM3NB == 7 && MFWS_TF_CM4 == 8, "texture functions");
_Static_assert(SB_SOVER == 2 && SB_STATE == 3 && SB_PLUSD == 4 && SB_VCM == 5 && SB_CDG == 6 &&
               SB_SDFU == 7 && SB_DRK == 8 && SB_ADC == 9, "shader blends");

static inline struct pectin_color_builder
color_builder(nir_builder *b)
{
   return (struct pectin_color_builder){ b, &color_ops };
}

nir_def *pectin_color_opcodes(struct pectin_color_builder, nir_def *rgb, uint32_t program, uint32_t block);
nir_def *pectin_color_program(struct pectin_color_builder, nir_def *rgba, uint32_t program, uint32_t block,
                              bool premultiplied, bool clamp);
nir_def *pectin_color_vcm(struct pectin_color_builder, uint32_t offset, nir_def *rgba, nir_def *scale, bool clamp);
nir_def *pectin_color_texfn(struct pectin_color_builder, unsigned tf, nir_def *rgba, nir_def *t, nir_def *other);
nir_def *pectin_color_round(struct pectin_color_builder, nir_def *rgba);
nir_def *pectin_color_blend(struct pectin_color_builder, unsigned sb, nir_def *src, nir_def *dst, bool raw);

_Static_assert(sizeof(struct tex_params) == 32 && offsetof(struct tex_params, w) == 16, "texture parameters");
_Static_assert(sizeof(struct level_params) == 16, "mip parameters");
nir_def *pectin_texture_fetch(struct pectin_color_builder, unsigned slot, int format, nir_def *x, nir_def *y,
                              nir_def *w, nir_def *h, nir_def *pitch, bool zero);
nir_def *pectin_texture_bilinear(struct pectin_color_builder, unsigned slot, int format, nir_def *s, nir_def *t,
                                 nir_def *w, nir_def *h, nir_def *pitch);
nir_def *pectin_texture_sample(struct pectin_color_builder, unsigned slot, int format, nir_def *uv, bool linear,
                               bool ycc_texels, bool next);
nir_def *pectin_texture_blur(struct pectin_color_builder, nir_def *uv);
nir_def *pectin_texture_dst(struct pectin_color_builder, bool xr, bool f16, bool xr2p, bool xr1p, bool raw);
nir_def *pectin_texture_box(struct pectin_color_builder, nir_def *u, nir_def *v, nir_def *radius);

_Static_assert(sizeof(((struct draw_params *)0)->st[0]) == 48 && POFF(tex) == 0, "stage parameters");
_Static_assert(MFWS_IN_TEX == 0 && MFWS_IN_XRG == 1 && MFWS_IN_AAAA == 2 && MFWS_IN_RRRR == 3 &&
               MFWS_IN_RRRG == 4 && MFWS_IN_BLK == 5 && MFWS_IN_WHT == 6 && MFWS_IN_ZERO == 7 &&
               MFWS_IN_CIR == 8 && MFWS_IN_SQR == 9 && MFWS_IN_DST == 10 && MFWS_IN_RRG == 11 &&
               MFWS_IN_RSD == 12 && MFWS_IN_GGGG == 13 && MFWS_IN_BBBB == 14 && MFWS_IN_INV == 15 &&
               MFWS_IN_AAA1 == 16 && MFWS_IN_RRR1 == 17 && MFWS_IN_REF == 18 && MFWS_IN_DFR == 19 &&
               MFWS_IN_DFA == 20 && MFWS_IN_SXR == 21 && MFWS_IN_SAR == 22 && MFWS_IN_ARA == 23 &&
               MFWS_IN_ARX == 24 && MFWS_IN_COUNT == 25, "fragment inputs");
_Static_assert(MFWS_OP_COLOR == 0 && MFWS_OP_IMG == 1 && MFWS_OP_MUA == 2 && MFWS_OP_M1A == 3 &&
               MFWS_OP_SHADOW == 4 && MFWS_OP_PNC == 5 && MFWS_OP_BDS == 6 && MFWS_OP_BVC == 8 &&
               MFWS_OP_VCM == 9 && MFWS_OP_LRP == 10 && MFWS_OP_ADD == 11 && MFWS_OP_SPL == 12 &&
               MFWS_OP_S1A == 13 && MFWS_OP_SDF_OUT == 16 && MFWS_OP_SDF_RIM == 17 && MFWS_OP_SDF_DKF == 18,
               "fragment operations");
nir_def *pectin_fragment_footprint(struct pectin_color_builder, nir_def *coordinate);
nir_def *pectin_fragment_stages(struct pectin_color_builder, uint64_t key, uint32_t program0, uint32_t program1,
                                nir_def *color, nir_def *uv0, nir_def *uv1, nir_def *one, nir_def *alpha, nir_def *dst);
#endif
