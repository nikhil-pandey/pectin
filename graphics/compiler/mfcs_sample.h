/* Mesa's inline operations for raw-memory texel access and filtering in
 * graphics-compiler. Include after the parameter and texture load helpers. */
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

/* Keep the integer and one-bit predicate operations distinct in Rust. */
static nir_def *
sample_bit_and(nir_builder *b, nir_def *x, nir_def *y)
{
   return nir_iand(b, x, y);
}

static nir_def *
sample_bit_or(nir_builder *b, nir_def *x, nir_def *y)
{
   return nir_ior(b, x, y);
}

static nir_def *
sample_tile_word(nir_builder *b, nir_def *target)
{
   if (target->num_components != 1 || target->bit_size != 32)
      abort();
   return nir_load_tlb_color_brcm(b, 1, 32, target, .base = 0, .component = 0);
}

static nir_def *
sample_mip_load(nir_builder *b, nir_def *offset)
{
   return nir_load_ubo(b, 4, 32, nir_imm_int(b, MFCS_PARAM_UBO), offset, .align_mul = 16, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

static nir_def *
sample_load_ubo(nir_builder *b, unsigned words, nir_def *index, nir_def *addr, unsigned align)
{
   return nir_load_ubo(b, words, 32, index, addr, .align_mul = align, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

static nir_def *
sample_load_ssbo(nir_builder *b, unsigned words, nir_def *index, nir_def *addr, unsigned align)
{
   return nir_load_ssbo(b, words, 32, index, addr, .align_mul = align, .align_offset = 0);
}

/* The packed words are 32-bit NIR operands. Narrow only at the store. */
static void
sample_store(nir_builder *b, nir_def *idx, nir_def *addr, nir_def *value, unsigned bytes)
{
   const unsigned words = bytes <= 4 ? 1 : bytes / 4;
   if (!bytes || bytes > 16 || (bytes & (bytes - 1)) || words != value->num_components)
      abort();
   if (bytes == 1)
      value = nir_u2u8(b, value);
   else if (bytes == 2)
      value = nir_u2u16(b, value);
   if (!value)
      abort();
   nir_store_ssbo(b, value, idx, addr, .align_mul = bytes, .write_mask = (1u << words) - 1);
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
   X(59, nir_fge_imm, nir_def *, double)                                          \
   X(60, nir_imul, nir_def *, nir_def *)                                          \
   X(61, nir_ushr, nir_def *, nir_def *)                                          \
   X(62, nir_ixor, nir_def *, nir_def *)                                          \
   X(63, sample_bit_and, nir_def *, nir_def *)                                    \
   X(64, sample_bit_or, nir_def *, nir_def *)                                     \
   X(65, nir_ult, nir_def *, nir_def *)                                           \
   X(66, nir_ushr_imm, nir_def *, unsigned)                                       \
   X(67, nir_iand_imm, nir_def *, uint64_t)                                       \
   X(68, nir_umin_imm, nir_def *, uint64_t)                                       \
   X(69, nir_ubitfield_extract_imm, nir_def *, unsigned, unsigned)                \
   X(70, nir_ibitfield_extract_imm, nir_def *, unsigned, unsigned)                \
   X(71, nir_mov, nir_def *)                                                      \
   X(72, nir_unpack_unorm_4x8, nir_def *)                                         \
   X(73, nir_unpack_half_2x16, nir_def *)                                         \
   X(74, nir_unpack_unorm_2x16, nir_def *)                                        \
   X(75, nir_format_unpack_r9g9b9e5, nir_def *)                                   \
   X(76, nir_format_unpack_11f11f10f, nir_def *)                                  \
   X(77, nir_format_srgb_to_linear, nir_def *)                                    \
   X(78, nir_format_linear_to_srgb, nir_def *)                                    \
   X(79, nir_fsat, nir_def *)                                                     \
   X(80, nir_pack_unorm_4x8, nir_def *)                                           \
   X(81, nir_pack_unorm_2x16, nir_def *)                                          \
   X(82, nir_format_pack_r9g9b9e5, nir_def *)                                     \
   X(83, nir_format_pack_11f11f10f, nir_def *)                                    \
   X(84, nir_pack_half_2x16_split, nir_def *, nir_def *)                          \
   X(85, sample_mip_load, nir_def *)                                              \
   X(86, nir_ishr, nir_def *, nir_def *)                                          \
   X(87, nir_ishr_imm, nir_def *, unsigned)                                       \
   X(88, nir_frcp, nir_def *)                                                     \
   X(89, nir_fsub_imm, double, nir_def *)                                         \
   X(90, sample_tile_word, nir_def *)

struct pectin_sample_ops {
#define FIELD(i, fn, ...) nir_def *(*fn)(nir_builder *, __VA_ARGS__);
   SAMPLE_BUILDERS(FIELD)
#undef FIELD
   nir_def *(*param)(nir_builder *, unsigned, unsigned);
   bool (*constant_zero)(const nir_def *);
   nir_def *(*load_ubo)(nir_builder *, unsigned, nir_def *, nir_def *, unsigned);
   nir_def *(*load_ssbo)(nir_builder *, unsigned, nir_def *, nir_def *, unsigned);
   void (*store)(nir_builder *, nir_def *, nir_def *, nir_def *, unsigned);
   nir_if *(*push_if)(nir_builder *, nir_def *);
   void (*pop_if)(nir_builder *, nir_if *);
};

static const struct pectin_sample_ops sample_ops = {
#define ENTRY(i, fn, ...) .fn = fn,
   SAMPLE_BUILDERS(ENTRY)
#undef ENTRY
   .param = param,
   .constant_zero = def_is_const_zero,
   .load_ubo = sample_load_ubo,
   .load_ssbo = sample_load_ssbo,
   .store = sample_store,
   .push_if = nir_push_if,
   .pop_if = nir_pop_if,
};

#define CHECK(i, fn, ...) _Static_assert(offsetof(struct pectin_sample_ops, fn) == (i) * 8, #fn);
SAMPLE_BUILDERS(CHECK)
#undef CHECK
#undef SAMPLE_BUILDERS

struct pectin_nir_alu {
   nir_builder *nir;
   const struct pectin_sample_ops *ops;
};

static struct pectin_nir_alu
nir_alu_builder(nir_builder *b)
{
   return (struct pectin_nir_alu){ b, &sample_ops };
}

struct pectin_sample_builder {
   struct pectin_nir_alu alu;
   uint32_t memory_base;
   const struct fmt_desc *format;
   uint32_t slot, parameter_base, swizzle, mip_slot_base;
   bool render;
   uint32_t *mip_used;
};

_Static_assert(MFCS_TEX_SSBO_BASE == 32 && MFCS_MAX_LEVELS == 15 && PARAM_TEX == 16 &&
               CS_PARAM_TEX_MIP == 288 && CS_PARAM_TEX_LAYERS == 4128, "texture parameter layout");

#if 0 /* Rust assembles the sample after selecting its optional sources. */
struct pectin_sample {
   struct pectin_sample_builder builder;
   nir_def *coord, *offset, *comparison, *lod, *bias, *minimum;
   struct sampler_key sampler;
   uint8_t dimension, array_channel, component, offset_channels;
   bool explicit_lod, implicit_lod, gather, query;
};
#endif

/* Mirror Mesa's raw tags. Leave unrecognized operations intact for diagnostics. */
_Static_assert(GLSL_SAMPLER_DIM_1D == 0 && GLSL_SAMPLER_DIM_2D == 1 && GLSL_SAMPLER_DIM_3D == 2 &&
               GLSL_SAMPLER_DIM_CUBE == 3, "sampler dimensions");
_Static_assert(nir_texop_tex == 0 && nir_texop_txb == 1 && nir_texop_txl == 2 && nir_texop_txd == 3 &&
               nir_texop_txf == 4 && nir_texop_txf_ms == 5 && nir_texop_txs == 8 && nir_texop_lod == 9 &&
               nir_texop_tg4 == 10 && nir_texop_query_levels == 11, "texture operations");

struct pectin_sample_info {
   uint32_t opcode, dimension;
   bool array, shadow;
};

struct pectin_sample_sources {
   nir_def *offset, *comparison, *lod, *bias, *minimum;
   uint8_t coord_components, component, offset_channels;
   bool fragment;
};

typedef struct pectin_sample_sources (*pectin_sample_reader)(nir_builder *, nir_tex_instr *, bool, bool, bool);

_Static_assert(MFCS_ADDR_CLAMP_EDGE == 0 && MFCS_ADDR_MIRROR_CLAMP_EDGE == 1 && MFCS_ADDR_REPEAT == 2 &&
               MFCS_ADDR_MIRROR_REPEAT == 3 && MFCS_ADDR_CLAMP_ZERO == 4 && MFCS_ADDR_CLAMP_BORDER == 5,
               "sampler address modes");
_Static_assert(MFCS_BORDER_OPAQUE_BLACK == 1 && MFCS_BORDER_OPAQUE_WHITE == 2, "sampler border colours");
_Static_assert(SMP_LOD_ONE == 256 && SMP_LOD_TOP == 4095, "sampler LOD encoding");
_Static_assert(sizeof(struct pectin_sample_ops) == 784 && _Alignof(struct pectin_sample_ops) == 8, "pectin_sample_ops");
_Static_assert(offsetof(struct pectin_sample_ops, param) == 728, "param");
_Static_assert(offsetof(struct pectin_sample_ops, constant_zero) == 736, "constant_zero");
_Static_assert(offsetof(struct pectin_sample_ops, load_ubo) == 744, "load_ubo");
_Static_assert(offsetof(struct pectin_sample_ops, load_ssbo) == 752, "load_ssbo");
_Static_assert(offsetof(struct pectin_sample_ops, store) == 760, "store");
_Static_assert(offsetof(struct pectin_sample_ops, push_if) == 768, "push_if");
_Static_assert(offsetof(struct pectin_sample_ops, pop_if) == 776, "pop_if");
_Static_assert(sizeof(struct pectin_sample_builder) == 64 && _Alignof(struct pectin_sample_builder) == 8, "pectin_sample_builder");
_Static_assert(sizeof(struct pectin_nir_alu) == 16 && _Alignof(struct pectin_nir_alu) == 8, "pectin_nir_alu");
_Static_assert(offsetof(struct pectin_nir_alu, nir) == 0, "nir");
_Static_assert(offsetof(struct pectin_nir_alu, ops) == 8, "ops");
_Static_assert(offsetof(struct pectin_sample_builder, alu) == 0, "alu");
_Static_assert(offsetof(struct pectin_sample_builder, memory_base) == 16, "memory_base");
_Static_assert(offsetof(struct pectin_sample_builder, format) == 24, "format");
_Static_assert(offsetof(struct pectin_sample_builder, slot) == 32, "slot");
_Static_assert(offsetof(struct pectin_sample_builder, parameter_base) == 36, "parameter_base");
_Static_assert(offsetof(struct pectin_sample_builder, swizzle) == 40, "swizzle");
_Static_assert(offsetof(struct pectin_sample_builder, mip_slot_base) == 44, "mip_slot_base");
_Static_assert(offsetof(struct pectin_sample_builder, render) == 48, "render");
_Static_assert(offsetof(struct pectin_sample_builder, mip_used) == 56, "mip_used");
_Static_assert(sizeof(struct pectin_sample_info) == 12 && _Alignof(struct pectin_sample_info) == 4 &&
               offsetof(struct pectin_sample_info, opcode) == 0 && offsetof(struct pectin_sample_info, dimension) == 4 &&
               offsetof(struct pectin_sample_info, array) == 8 && offsetof(struct pectin_sample_info, shadow) == 9,
               "pectin_sample_info");
_Static_assert(sizeof(struct pectin_sample_sources) == 48 && _Alignof(struct pectin_sample_sources) == 8 &&
               offsetof(struct pectin_sample_sources, offset) == 0 && offsetof(struct pectin_sample_sources, comparison) == 8 &&
               offsetof(struct pectin_sample_sources, lod) == 16 && offsetof(struct pectin_sample_sources, bias) == 24 &&
               offsetof(struct pectin_sample_sources, minimum) == 32 &&
               offsetof(struct pectin_sample_sources, coord_components) == 40 &&
               offsetof(struct pectin_sample_sources, component) == 41 &&
               offsetof(struct pectin_sample_sources, offset_channels) == 42 &&
               offsetof(struct pectin_sample_sources, fragment) == 43, "pectin_sample_sources");

#ifdef PECTIN_COMPILER_COMPARISON
nir_def *pectin_sample_lower(struct pectin_sample_builder, struct pectin_sample_info, struct sampler_key,
                             nir_def *, nir_tex_instr *, pectin_sample_reader);

nir_def *pectin_texel_mip(struct pectin_sample_builder, nir_def *lod);
nir_def *pectin_texel_levels(struct pectin_sample_builder);
nir_def *pectin_texel_size(struct pectin_sample_builder, nir_def *lod, uint8_t dimension, bool array, uint8_t count);
nir_def *pectin_texel_read_ms(struct pectin_sample_builder, nir_def *coord, nir_def *sample);
nir_def *pectin_texel_read(struct pectin_sample_builder, nir_def *coord, nir_def *lod, uint8_t dimension, bool array);
nir_def *pectin_texel_swizzle(struct pectin_sample_builder, nir_def *value, uint8_t count);
void pectin_texel_write_at(struct pectin_sample_builder, nir_def *idx, nir_def *addr, nir_def *value);
#endif

static struct pectin_sample_builder
sample_builder(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned slot)
{
   return (struct pectin_sample_builder) {
      .alu = nir_alu_builder(b), .memory_base = lc->tex_mem_base, .format = f, .slot = slot,
      .parameter_base = lc->tex_param_base,
      .swizzle = lc->tex_swz && slot < MFCS_MAX_TEXTURES ? lc->tex_swz[slot] : 0,
      .render = lc->ubo,
      .mip_slot_base = lc->mip_slot_base,
      .mip_used = lc->mip_used,
   };
}

static struct pectin_sample_info
sample_info(const nir_tex_instr *tex)
{
   return (struct pectin_sample_info){tex->op, tex->sampler_dim, tex->is_array, tex->is_shadow};
}

static struct pectin_sample_sources
sample_sources(nir_builder *b, nir_tex_instr *tex, bool comparison, bool level, bool bias)
{
   nir_def *off = nir_get_tex_src(tex, nir_tex_src_offset);
   return (struct pectin_sample_sources){
      .offset = off,
      .comparison = comparison ? nir_get_tex_src(tex, nir_tex_src_comparator) : NULL,
      .lod = level ? nir_get_tex_src(tex, nir_tex_src_lod) : NULL,
      .bias = bias ? nir_get_tex_src(tex, nir_tex_src_bias) : NULL,
      .minimum = nir_get_tex_src(tex, nir_tex_src_min_lod),
      .coord_components = tex->is_array ? tex->coord_components : 0,
      .component = tex->component,
      .offset_channels = off ? off->num_components : 0,
      .fragment = b->shader->info.stage == MESA_SHADER_FRAGMENT,
   };
}

#ifdef PECTIN_COMPILER_COMPARISON
enum { SAMPLE_1D = 1, SAMPLE_2D, SAMPLE_3D, SAMPLE_CUBE };

static uint8_t
sample_dimension(enum glsl_sampler_dim dim)
{
   return dim == GLSL_SAMPLER_DIM_1D ? SAMPLE_1D : dim == GLSL_SAMPLER_DIM_3D ? SAMPLE_3D :
          dim == GLSL_SAMPLER_DIM_CUBE ? SAMPLE_CUBE : dim == GLSL_SAMPLER_DIM_2D ? SAMPLE_2D : 0;
}

#if 0 /* The detached sample fixture uses the same Rust decisions as production. */
static struct pectin_sample
sample_inputs(struct pectin_sample_builder builder, nir_tex_instr *tex, struct sampler_key key, nir_def *coord)
{
   nir_def *off = nir_get_tex_src(tex, nir_tex_src_offset);
   const struct pectin_sample sample = {
      .builder = builder,
      .coord = coord,
      .offset = off,
      .comparison = tex->is_shadow ? nir_get_tex_src(tex, nir_tex_src_comparator) : NULL,
      .lod = tex->op == nir_texop_txl ? nir_get_tex_src(tex, nir_tex_src_lod) : NULL,
      .bias = tex->op == nir_texop_txb ? nir_get_tex_src(tex, nir_tex_src_bias) : NULL,
      .minimum = nir_get_tex_src(tex, nir_tex_src_min_lod),
      .sampler = key,
      .dimension = sample_dimension(tex->sampler_dim),
      .array_channel = tex->is_array ? tex->coord_components - 1 : 0,
      .component = tex->component,
      .offset_channels = off ? off->num_components : 0,
      .explicit_lod = tex->op == nir_texop_txl,
      .implicit_lod = builder.alu.nir->shader->info.stage == MESA_SHADER_FRAGMENT &&
                      (tex->op == nir_texop_tex || tex->op == nir_texop_txb || tex->op == nir_texop_lod),
      .gather = tex->op == nir_texop_tg4,
      .query = tex->op == nir_texop_lod,
   };
   return sample;
}

#endif

static nir_def *
lower_sample(struct pectin_sample_builder builder, nir_tex_instr *tex, const struct sampler_key *s, nir_def *coord)
{
   return pectin_sample_lower(builder, sample_info(tex), *s, coord, tex, sample_sources);
}
#endif

#endif
