/* Private Mesa adapter for the Rust compositor shaders. Included after
 * g_dev, draw_params and ubo_load. Supply the inline functions here so the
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

/* The Rust adapter distinguishes predicate operations from integer bit operations. */
static nir_def *
color_bit_and(nir_builder *b, nir_def *x, nir_def *y)
{
   return nir_iand(b, x, y);
}

static nir_def *
color_bit_or(nir_builder *b, nir_def *x, nir_def *y)
{
   return nir_ior(b, x, y);
}

static nir_def *
color_pred_channel(nir_builder *b, nir_def *x, unsigned index)
{
   return color_channel(b, x, index);
}

static nir_def *
color_indexed_param(nir_builder *b, unsigned n, nir_def *offset)
{
   if (n == 0 || n > 4 || offset->num_components != 1)
      abort();
   return ubo_load(b, n, 1, offset);
}

/* Variable roles match VariableKind in color_nir.rs. Mesa owns all variables. */
static nir_variable *
color_variable(nir_builder *b, unsigned kind, unsigned slot, const char *name)
{
   if (kind == 5 || kind == 6) {
      static const unsigned attributes[] = {VERT_ATTRIB_GENERIC0, VERT_ATTRIB_GENERIC1, VERT_ATTRIB_GENERIC2};
      if (slot >= 3)
         abort();
      nir_variable *v = nir_variable_create(b->shader, nir_var_shader_in,
                                            kind == 5 ? glsl_vec_type(2) : glsl_vec4_type(), name);
      v->data.location = attributes[slot];
      return v;
   }
   if (slot > 1)
      abort();
   if (kind == 7 || kind == 8) {
      nir_variable *v = nir_variable_create(b->shader, nir_var_shader_out, glsl_vec4_type(), name);
      v->data.location = kind == 7 ? VARYING_SLOT_POS : slot ? VARYING_SLOT_VAR1 : VARYING_SLOT_VAR0;
      return v;
   }
   if (kind == 0) {
      nir_variable *v = nir_variable_create(b->shader, nir_var_shader_in, glsl_vec4_type(), name);
      v->data.location = slot ? VARYING_SLOT_VAR1 : VARYING_SLOT_VAR0;
      v->data.interpolation = INTERP_MODE_SMOOTH;
      return v;
   }
   if (kind == 1 || kind == 2) {
      nir_variable *v = nir_variable_create(b->shader, nir_var_shader_out,
                                            kind == 2 ? glsl_uint_type() : glsl_vec4_type(), name);
      v->data.location = slot ? FRAG_RESULT_DATA1 : FRAG_RESULT_DATA0;
      return v;
   }
   if (kind == 3 || kind == 4)
      return nir_local_variable_create(b->impl, kind == 3 ? glsl_int_type() : glsl_vec4_type(), name);
   abort();
}

static void
color_store(nir_builder *b, nir_variable *var, nir_def *value)
{
   if (var->data.mode == nir_var_shader_in || value->num_components != glsl_get_vector_elements(var->type))
      abort();
   nir_store_var(b, var, value, (1u << value->num_components) - 1);
}

static nir_if *
color_push_if(nir_builder *b, nir_def *predicate)
{
   if (predicate->bit_size != 1 || predicate->num_components != 1)
      abort();
   return nir_push_if(b, predicate);
}

static void
color_break_if(nir_builder *b, nir_def *predicate)
{
   if (predicate->bit_size != 1 || predicate->num_components != 1)
      abort();
   nir_break_if(b, predicate);
}

static nir_def *
color_if_phi(nir_builder *b, nir_def *left, nir_def *right)
{
   if (left->num_components != right->num_components || left->bit_size != right->bit_size)
      abort();
   return nir_if_phi(b, left, right);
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
   X(67, nir_ddy, nir_def *)                                                    \
   X(68, nir_f2u32, nir_def *)                                                  \
   X(69, nir_imm_bool, bool)                                                    \
   X(70, nir_ilt, nir_def *, nir_def *)                                         \
   X(71, nir_umax, nir_def *, nir_def *)                                        \
   X(72, nir_ishl, nir_def *, nir_def *)                                        \
   X(73, nir_ior_imm, nir_def *, uint64_t)                                      \
   X(74, nir_ieq, nir_def *, nir_def *)                                         \
   X(75, nir_b2i32, nir_def *)                                                  \
   X(76, nir_f2f16_rtne, nir_def *)                                             \
   X(77, nir_f2f32, nir_def *)                                                  \
   X(78, nir_ige_imm, nir_def *, uint64_t)                                      \
   X(79, color_bit_and, nir_def *, nir_def *)                                   \
   X(80, color_bit_or, nir_def *, nir_def *)                                    \
   X(81, color_pred_channel, nir_def *, unsigned)                               \
   X(82, color_indexed_param, unsigned, nir_def *)                              \
   X(83, nir_load_var, nir_variable *)

struct pectin_color_ops {
#define FIELD(i, fn, ...) nir_def *(*fn)(nir_builder *, __VA_ARGS__);
   COLOR_BUILDERS(FIELD)
#undef FIELD
   void (*demote_if)(nir_builder *, nir_def *);
   nir_variable *(*variable)(nir_builder *, unsigned, unsigned, const char *);
   void (*store)(nir_builder *, nir_variable *, nir_def *);
   nir_loop *(*push_loop)(nir_builder *);
   void (*break_if)(nir_builder *, nir_def *);
   void (*pop_loop)(nir_builder *, nir_loop *);
   nir_if *(*push_if)(nir_builder *, nir_def *);
   nir_if *(*push_else)(nir_builder *, nir_if *);
   void (*pop_if)(nir_builder *, nir_if *);
   nir_def *(*if_phi)(nir_builder *, nir_def *, nir_def *);
   uint32_t blend, bvcm, bvcm_ok, sdf_k, tf, hk;
   uint32_t tex, alpha_off, alpha_pitch, ycc, ycc2p, next, next_mix, blur_crop;
   uint32_t st, vcm, vcm_ok, param_stride;
   uint32_t glass, blur_off, blur_w, blur_edr, cs_n, vb, vb_edr, copy_rc, glass_cm, glass_op;
};

#define CHECK(i, fn, ...) _Static_assert(offsetof(struct pectin_color_ops, fn) == (i) * 8, #fn);
COLOR_BUILDERS(CHECK)
#undef CHECK
#define OFFSET(name, offset) _Static_assert(offsetof(struct pectin_color_ops, name) == offset, #name)
OFFSET(demote_if, 672);
OFFSET(variable, 680);
OFFSET(store, 688);
OFFSET(push_loop, 696);
OFFSET(break_if, 704);
OFFSET(pop_loop, 712);
OFFSET(push_if, 720);
OFFSET(push_else, 728);
OFFSET(pop_if, 736);
OFFSET(if_phi, 744);
OFFSET(blend, 752);
OFFSET(bvcm, 756);
OFFSET(bvcm_ok, 760);
OFFSET(sdf_k, 764);
OFFSET(tf, 768);
OFFSET(hk, 772);
OFFSET(tex, 776);
OFFSET(alpha_off, 780);
OFFSET(alpha_pitch, 784);
OFFSET(ycc, 788);
OFFSET(ycc2p, 792);
OFFSET(next, 796);
OFFSET(next_mix, 800);
OFFSET(blur_crop, 804);
OFFSET(st, 808);
OFFSET(vcm, 812);
OFFSET(vcm_ok, 816);
OFFSET(param_stride, 820);
OFFSET(glass, 824);
OFFSET(blur_off, 828);
OFFSET(blur_w, 832);
OFFSET(blur_edr, 836);
OFFSET(cs_n, 840);
OFFSET(vb, 844);
OFFSET(vb_edr, 848);
OFFSET(copy_rc, 852);
OFFSET(glass_cm, 856);
OFFSET(glass_op, 860);
#undef OFFSET
_Static_assert(sizeof(struct pectin_color_ops) == 864 && _Alignof(struct pectin_color_ops) == 8, "color ops");

static const struct pectin_color_ops color_ops = {
#define CALLBACK(i, fn, ...) .fn = fn,
   COLOR_BUILDERS(CALLBACK)
#undef CALLBACK
   .demote_if = color_demote_if,
   .variable = color_variable,
   .store = color_store,
   .push_loop = nir_push_loop,
   .break_if = color_break_if,
   .pop_loop = nir_pop_loop,
   .push_if = color_push_if,
   .push_else = nir_push_else,
   .pop_if = nir_pop_if,
   .if_phi = color_if_phi,
   .blend = POFF(blend), .bvcm = POFF(bvcm), .bvcm_ok = POFF(bvcm_ok),
   .sdf_k = POFF(sdf_k), .tf = POFF(tf), .hk = POFF(hk),
   .tex = POFF(tex), .alpha_off = POFF(alpha_off), .alpha_pitch = POFF(alpha_pitch),
   .ycc = POFF(ycc), .ycc2p = POFF(ycc2p), .next = POFF(next),
   .next_mix = POFF(next_mix), .blur_crop = POFF(blur_crop),
   .glass = POFF(glass), .blur_off = POFF(blur_off), .blur_w = POFF(blur_w), .blur_edr = POFF(blur_edr),
   .cs_n = POFF(cs_n), .vb = POFF(vb), .vb_edr = POFF(vb_edr), .copy_rc = POFF(copy_rc),
   .glass_cm = POFF(glass_cm), .glass_op = POFF(glass_op),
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

_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8, "pipeline_ffi.rs MesaBuilder");

static inline struct pectin_color_builder
begin_color_shader(void *storage, bool fragment, nir_shader **root)
{
   nir_builder *b = storage;
   *b = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_VERTEX,
                                       mf_nir_options(&g_dev), fragment ? "mfws_fs" : "mfws_vs");
   *root = b->shader;
   return color_builder(b);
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
_Static_assert(MFWS_OP_GLASS == 7 && MFWS_OP_BLUR == 14 && MFWS_OP_VBLUR == 15 && MFWS_OP_COPY_CLAMP == 19 &&
               MFWS_OP_GLASS_TEX == 20 && MFWS_OP_CS_CAP_DS == 21 && MFWS_OP_CS_BLUR == 22 &&
               MFWS_OP_HDR_BACKDROP_QUARTER == 23 && MFWS_OP_COUNT == 24, "fragment effects");
#ifdef PECTIN_COMPOSITOR_COMPARISON
void pectin_build_vertex(struct pectin_color_builder);
void pectin_build_fragment(struct pectin_color_builder, uint64_t key, const uint32_t programs[31]);
#endif
nir_def *pectin_fragment_stages(struct pectin_color_builder, uint64_t key, uint32_t program0, uint32_t program1,
                                nir_def *color, nir_def *uv0, nir_def *uv1, nir_def *one, nir_def *alpha, nir_def *dst);
#endif
