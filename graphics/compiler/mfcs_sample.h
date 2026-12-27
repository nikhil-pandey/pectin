/* Mesa's inline operations for the raw-memory sampling builders in
 * graphics-compiler. Include after the low-level texture access helpers. */
#ifndef PECTIN_MFCS_SAMPLE_H
#define PECTIN_MFCS_SAMPLE_H

static nir_def *
sample_channel(nir_builder *b, nir_def *value, unsigned index)
{
   if (index >= value->num_components)
      abort();
   return nir_channel(b, value, index);
}

static nir_def *
sample_trim(nir_builder *b, nir_def *value, unsigned channels)
{
   if (!channels || channels > value->num_components)
      abort();
   return nir_trim_vector(b, value, channels);
}

/* The typed function pointers check the native Mesa signatures. */
#define SAMPLE_BUILDERS(X)                                                        \
   X(0, sample_channel, nir_def *, unsigned)                                      \
   X(1, sample_trim, nir_def *, unsigned)                                         \
   X(2, nir_imm_float, float)                                                     \
   X(3, nir_imm_int, int)                                                         \
   X(4, nir_imm_bool, bool)                                                       \
   X(5, nir_imm_ivec4, int, int, int, int)                                        \
   X(6, nir_imm_vec4, float, float, float, float)                                 \
   X(7, nir_imm_vec3, float, float, float)                                        \
   X(8, nir_vec2, nir_def *, nir_def *)                                           \
   X(9, nir_vec3, nir_def *, nir_def *, nir_def *)                                \
   X(10, nir_vec4, nir_def *, nir_def *, nir_def *, nir_def *)                    \
   X(11, nir_fabs, nir_def *)                                                     \
   X(12, nir_fneg, nir_def *)                                                     \
   X(13, nir_flog2, nir_def *)                                                    \
   X(14, nir_f2i32, nir_def *)                                                    \
   X(15, nir_f2u32, nir_def *)                                                    \
   X(16, nir_i2f32, nir_def *)                                                    \
   X(17, nir_u2f32, nir_def *)                                                    \
   X(18, nir_ffloor, nir_def *)                                                   \
   X(19, nir_fceil, nir_def *)                                                    \
   X(20, nir_fround_even, nir_def *)                                              \
   X(21, nir_ddx, nir_def *)                                                      \
   X(22, nir_ddy, nir_def *)                                                      \
   X(23, nir_b2f32, nir_def *)                                                    \
   X(24, nir_inot, nir_def *)                                                     \
   X(25, nir_iand, nir_def *, nir_def *)                                          \
   X(26, nir_ior, nir_def *, nir_def *)                                           \
   X(27, nir_bcsel, nir_def *, nir_def *, nir_def *)                              \
   X(28, nir_fmin, nir_def *, nir_def *)                                          \
   X(29, nir_fmax, nir_def *, nir_def *)                                          \
   X(30, nir_fmul, nir_def *, nir_def *)                                          \
   X(31, nir_fdiv, nir_def *, nir_def *)                                          \
   X(32, nir_fadd, nir_def *, nir_def *)                                          \
   X(33, nir_fsub, nir_def *, nir_def *)                                          \
   X(34, nir_fdot, nir_def *, nir_def *)                                          \
   X(35, nir_iadd, nir_def *, nir_def *)                                          \
   X(36, nir_isub, nir_def *, nir_def *)                                          \
   X(37, nir_imin, nir_def *, nir_def *)                                          \
   X(38, nir_imax, nir_def *, nir_def *)                                          \
   X(39, nir_umin, nir_def *, nir_def *)                                          \
   X(40, nir_umax, nir_def *, nir_def *)                                          \
   X(41, nir_irem, nir_def *, nir_def *)                                          \
   X(42, nir_flrp, nir_def *, nir_def *, nir_def *)                               \
   X(43, nir_fadd_imm, nir_def *, double)                                         \
   X(44, nir_fmul_imm, nir_def *, double)                                         \
   X(45, nir_iadd_imm, nir_def *, uint64_t)                                       \
   X(46, nir_imul_imm, nir_def *, uint64_t)                                       \
   X(47, nir_udiv_imm, nir_def *, uint64_t)                                       \
   X(48, nir_ishl_imm, nir_def *, unsigned)                                       \
   X(49, nir_flt, nir_def *, nir_def *)                                           \
   X(50, nir_feq, nir_def *, nir_def *)                                           \
   X(51, nir_fge, nir_def *, nir_def *)                                           \
   X(52, nir_fneu, nir_def *, nir_def *)                                          \
   X(53, nir_ige, nir_def *, nir_def *)                                           \
   X(54, nir_ilt, nir_def *, nir_def *)                                           \
   X(55, nir_ige_imm, nir_def *, uint64_t)                                        \
   X(56, nir_ilt_imm, nir_def *, uint64_t)                                        \
   X(57, nir_ieq_imm, nir_def *, uint64_t)                                        \
   X(58, nir_ult_imm, nir_def *, uint64_t)                                        \
   X(59, nir_fge_imm, nir_def *, double)

struct pectin_sample_ops {
#define FIELD(i, fn, ...) nir_def *(*fn)(nir_builder *, __VA_ARGS__);
   SAMPLE_BUILDERS(FIELD)
#undef FIELD
   nir_def *(*param)(nir_builder *, unsigned, unsigned);
   nir_def *(*levels)(nir_builder *, const struct lower_ctx *, unsigned);
   nir_def *(*mip)(nir_builder *, const struct lower_ctx *, unsigned, nir_def *);
   nir_def *(*layers)(nir_builder *, const struct lower_ctx *, unsigned, bool, nir_def *);
   nir_def *(*offset)(nir_builder *, const struct fmt_desc *, nir_def *, nir_def *, nir_def *, nir_def *);
   nir_def *(*fetch)(nir_builder *, const struct lower_ctx *, const struct fmt_desc *, unsigned,
                     nir_def *, nir_def *, nir_def *, nir_def *, nir_def *);
};

static const struct pectin_sample_ops sample_ops = {
#define ENTRY(i, fn, ...) .fn = fn,
   SAMPLE_BUILDERS(ENTRY)
#undef ENTRY
   .param = param,
   .levels = tex_levels,
   .mip = mip_param,
   .layers = tex_layers,
   .offset = layer_off,
   .fetch = fetch_at,
};

#define CHECK(i, fn, ...) _Static_assert(offsetof(struct pectin_sample_ops, fn) == (i) * 8, #fn);
SAMPLE_BUILDERS(CHECK)
#undef CHECK
#undef SAMPLE_BUILDERS

struct pectin_sample_builder {
   nir_builder *nir;
   const struct pectin_sample_ops *ops;
   const struct lower_ctx *lower;
   const struct fmt_desc *format;
   uint32_t slot, size_offset;
};

enum { SAMPLE_1D = 1, SAMPLE_2D, SAMPLE_3D, SAMPLE_CUBE };

struct pectin_sample {
   struct pectin_sample_builder builder;
   nir_def *coord, *offset, *comparison, *lod, *bias, *minimum;
   struct sampler_key sampler;
   uint8_t dimension, array_channel, component, offset_channels;
   bool explicit_lod, implicit_lod, gather, query;
};

_Static_assert(MFCS_ADDR_CLAMP_EDGE == 0 && MFCS_ADDR_MIRROR_CLAMP_EDGE == 1 && MFCS_ADDR_REPEAT == 2 &&
               MFCS_ADDR_MIRROR_REPEAT == 3 && MFCS_ADDR_CLAMP_ZERO == 4 && MFCS_ADDR_CLAMP_BORDER == 5,
               "sampler address modes");
_Static_assert(MFCS_BORDER_OPAQUE_BLACK == 1 && MFCS_BORDER_OPAQUE_WHITE == 2, "sampler border colours");
_Static_assert(SMP_LOD_ONE == 256 && SMP_LOD_TOP == 4095, "sampler LOD encoding");
_Static_assert(sizeof(struct pectin_sample_ops) == 528 && _Alignof(struct pectin_sample_ops) == 8, "pectin_sample_ops");
_Static_assert(offsetof(struct pectin_sample_ops, param) == 480, "param");
_Static_assert(offsetof(struct pectin_sample_ops, levels) == 488, "levels");
_Static_assert(offsetof(struct pectin_sample_ops, mip) == 496, "mip");
_Static_assert(offsetof(struct pectin_sample_ops, layers) == 504, "layers");
_Static_assert(offsetof(struct pectin_sample_ops, offset) == 512, "offset");
_Static_assert(offsetof(struct pectin_sample_ops, fetch) == 520, "fetch");
_Static_assert(sizeof(struct pectin_sample_builder) == 40 && _Alignof(struct pectin_sample_builder) == 8, "pectin_sample_builder");
_Static_assert(offsetof(struct pectin_sample_builder, nir) == 0, "nir");
_Static_assert(offsetof(struct pectin_sample_builder, ops) == 8, "ops");
_Static_assert(offsetof(struct pectin_sample_builder, lower) == 16, "lower");
_Static_assert(offsetof(struct pectin_sample_builder, format) == 24, "format");
_Static_assert(offsetof(struct pectin_sample_builder, slot) == 32, "slot");
_Static_assert(offsetof(struct pectin_sample_builder, size_offset) == 36, "size_offset");
_Static_assert(sizeof(struct pectin_sample) == 112 && _Alignof(struct pectin_sample) == 8, "pectin_sample");
_Static_assert(offsetof(struct pectin_sample, builder) == 0, "builder");
_Static_assert(offsetof(struct pectin_sample, coord) == 40, "coord");
_Static_assert(offsetof(struct pectin_sample, offset) == 48, "offset");
_Static_assert(offsetof(struct pectin_sample, comparison) == 56, "comparison");
_Static_assert(offsetof(struct pectin_sample, lod) == 64, "lod");
_Static_assert(offsetof(struct pectin_sample, bias) == 72, "bias");
_Static_assert(offsetof(struct pectin_sample, minimum) == 80, "minimum");
_Static_assert(offsetof(struct pectin_sample, sampler) == 88, "sampler");
_Static_assert(offsetof(struct pectin_sample, dimension) == 104, "dimension");
_Static_assert(offsetof(struct pectin_sample, array_channel) == 105, "array_channel");
_Static_assert(offsetof(struct pectin_sample, component) == 106, "component");
_Static_assert(offsetof(struct pectin_sample, offset_channels) == 107, "offset_channels");
_Static_assert(offsetof(struct pectin_sample, explicit_lod) == 108, "explicit_lod");
_Static_assert(offsetof(struct pectin_sample, implicit_lod) == 109, "implicit_lod");
_Static_assert(offsetof(struct pectin_sample, gather) == 110, "gather");
_Static_assert(offsetof(struct pectin_sample, query) == 111, "query");

nir_def *pectin_sample_lower(const struct pectin_sample *sample);

static nir_def *
lower_sample(nir_builder *b, const struct lower_ctx *lc, nir_tex_instr *tex, const struct fmt_desc *f,
             unsigned slot, const struct sampler_key *s, nir_def *coord)
{
   nir_def *off = nir_get_tex_src(tex, nir_tex_src_offset);
   const struct pectin_sample sample = {
      .builder = { b, &sample_ops, lc, f, slot, PARAM_TEX + 16 * (lc->tex_param_base + slot) },
      .coord = coord,
      .offset = off,
      .comparison = tex->is_shadow ? nir_get_tex_src(tex, nir_tex_src_comparator) : NULL,
      .lod = tex->op == nir_texop_txl ? nir_get_tex_src(tex, nir_tex_src_lod) : NULL,
      .bias = tex->op == nir_texop_txb ? nir_get_tex_src(tex, nir_tex_src_bias) : NULL,
      .minimum = nir_get_tex_src(tex, nir_tex_src_min_lod),
      .sampler = *s,
      .dimension = tex->sampler_dim == GLSL_SAMPLER_DIM_1D ? SAMPLE_1D :
                   tex->sampler_dim == GLSL_SAMPLER_DIM_3D ? SAMPLE_3D :
                   tex->sampler_dim == GLSL_SAMPLER_DIM_CUBE ? SAMPLE_CUBE : SAMPLE_2D,
      .array_channel = tex->is_array ? tex->coord_components - 1 : 0,
      .component = tex->component,
      .offset_channels = off ? off->num_components : 0,
      .explicit_lod = tex->op == nir_texop_txl,
      .implicit_lod = b->shader->info.stage == MESA_SHADER_FRAGMENT &&
                      (tex->op == nir_texop_tex || tex->op == nir_texop_txb || tex->op == nir_texop_lod),
      .gather = tex->op == nir_texop_tg4,
      .query = tex->op == nir_texop_lod,
   };
   return pectin_sample_lower(&sample);
}

#endif
