/* Private Mesa adapter for the Rust fragment color builders. Included by mfws.c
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
   X(36, nir_unpack_half_2x16, nir_def *)

struct pectin_color_ops {
#define FIELD(i, fn, ...) nir_def *(*fn)(nir_builder *, __VA_ARGS__);
   COLOR_BUILDERS(FIELD)
#undef FIELD
   uint32_t blend, bvcm, bvcm_ok, sdf_k, tf, hk;
};

#define CHECK(i, fn, ...) _Static_assert(offsetof(struct pectin_color_ops, fn) == (i) * 8, #fn);
COLOR_BUILDERS(CHECK)
#undef CHECK
#define OFFSET(name, offset) _Static_assert(offsetof(struct pectin_color_ops, name) == offset, #name)
OFFSET(blend, 296);
OFFSET(bvcm, 300);
OFFSET(bvcm_ok, 304);
OFFSET(sdf_k, 308);
OFFSET(tf, 312);
OFFSET(hk, 316);
#undef OFFSET
_Static_assert(sizeof(struct pectin_color_ops) == 320 && _Alignof(struct pectin_color_ops) == 8, "color ops");

static const struct pectin_color_ops color_ops = {
#define CALLBACK(i, fn, ...) .fn = fn,
   COLOR_BUILDERS(CALLBACK)
#undef CALLBACK
   .blend = POFF(blend), .bvcm = POFF(bvcm), .bvcm_ok = POFF(bvcm_ok),
   .sdf_k = POFF(sdf_k), .tf = POFF(tf), .hk = POFF(hk),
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
#endif
