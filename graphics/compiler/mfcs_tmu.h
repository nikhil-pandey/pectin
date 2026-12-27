/* Private Mesa texture instruction adapter for graphics-compiler. */
#ifndef PECTIN_MFCS_TMU_H
#define PECTIN_MFCS_TMU_H

enum {
   OP_OTHER, OP_TEX, OP_TXL, OP_FILTERED, OP_FETCH, OP_FETCH_MS, OP_GATHER, OP_SIZE, OP_LEVELS, OP_LOD,
};
enum { RESULT_OTHER, RESULT_FLOAT, RESULT_INTEGER };

struct pectin_texture_op {
   uint32_t texture, sampler;
   uint8_t op, dimension, result;
   bool array, shadow, offset, minimum;
};

enum {
   USE_TMU, MEMORY_FETCH, MEMORY_FETCH_MS, SAMPLE_MEMORY, TEXTURE_SIZE_QUERY, TEXTURE_LEVELS_QUERY, TEXTURE_LOD_QUERY, RETURN_ZERO,
   NO_TEXTURE, NO_SAMPLER, TMU_REQUIRED, BAD_READ, BAD_GATHER, BAD_OPERATION,
};

struct pectin_texture_plan {
   uint8_t action, unit, sampler;
   bool wide, rect, zero_lod, quantize, round;
};

struct pectin_tmu_binding {
   struct pectin_sampler_state state;
   uint32_t levels;
   uint8_t format, owned_bo;
   bool sampled, needs_mips;
};
_Static_assert(sizeof(struct pectin_tmu_binding) == 24 && _Alignof(struct pectin_tmu_binding) == 4 &&
               offsetof(struct pectin_tmu_binding, state) == 0 && offsetof(struct pectin_tmu_binding, levels) == 16 &&
               offsetof(struct pectin_tmu_binding, format) == 20 && offsetof(struct pectin_tmu_binding, owned_bo) == 21 &&
               offsetof(struct pectin_tmu_binding, sampled) == 22 && offsetof(struct pectin_tmu_binding, needs_mips) == 23,
               "pectin_tmu_binding");

/* Lend the original argument and inline sampler keys and selected binding.
 * A fetch also reads active texture and written buffer handles. A format
 * of UINT8_MAX rejects the binding before any shadow is acquired. */
struct pectin_tmu_binding pectin_cs_texture(
   struct rp_unit unit, const struct mfcs_texture textures[MFCS_MAX_TEXTURES],
   const struct sampler_key samplers[MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS],
   const uint32_t swizzles[MFCS_MAX_TEXTURES], struct compute_fetches fetches, uint32_t active,
   const struct mfcs_buffer buffers[MFCS_MAX_BUFFERS], uint32_t written);
struct pectin_tmu_binding pectin_draw_texture(
   struct rp_unit unit, const struct mfcs_texture *texture,
   const struct sampler_key samplers[MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS], bool read_only);

/* Project the Rust catalog for the native format and TMU reference checks. */
static inline int
tmu_format(const struct fmt_desc *f, enum mf_format *mf, uint8_t sw[4], bool *is32)
{
   *is32 = f->wide;
   if (f->tmu == UINT8_MAX)
      return 0;
   *mf = f->tmu;
   memcpy(sw, f->swizzle, 4);
   return 1;
}

nir_def *pectin_texture_result(struct pectin_texture_op, struct pectin_sample_builder, nir_def *value,
                               uint8_t components, uint8_t bits);
enum {
   STORE_RENDER, STORE_DEFERRED, STORE_MISSING, STORE_MISMATCH, STORE_DIRECT, STORE_INTEGER, STORE_FLOAT,
};
uint8_t pectin_image_store(bool render, bool subpass, const struct fmt_desc *, bool integer, uint8_t bits);

struct pectin_texture_usage {
   uint32_t textures, samplers, tmu_textures, tmu_samplers, pairs[MFCS_MAX_TEXTURES];
};

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_SAMPLERS == 16 && MF_AIR_INLINE_SAMPLER_BASE == 16 &&
               MF_AIR_MAX_INLINE_SAMPLERS == 8 && MF_MAX_DRAW_TEXTURES == 24 && MF_CS_MAX_TEXTURES == 16,
               "texture and sampler slots");
_Static_assert(sizeof(struct rp_unit) == 2 && _Alignof(struct rp_unit) == 1 &&
               offsetof(struct rp_unit, tex) == 0 && offsetof(struct rp_unit, smp) == 1, "rp_unit");
_Static_assert(sizeof(struct pectin_texture_op) == 16 && _Alignof(struct pectin_texture_op) == 4 &&
               offsetof(struct pectin_texture_op, texture) == 0 && offsetof(struct pectin_texture_op, sampler) == 4 &&
               offsetof(struct pectin_texture_op, op) == 8 && offsetof(struct pectin_texture_op, dimension) == 9 &&
               offsetof(struct pectin_texture_op, result) == 10 && offsetof(struct pectin_texture_op, array) == 11 &&
               offsetof(struct pectin_texture_op, shadow) == 12 && offsetof(struct pectin_texture_op, offset) == 13 &&
               offsetof(struct pectin_texture_op, minimum) == 14, "pectin_texture_op");
_Static_assert(sizeof(struct pectin_texture_plan) == 8 && _Alignof(struct pectin_texture_plan) == 1 &&
               offsetof(struct pectin_texture_plan, action) == 0 && offsetof(struct pectin_texture_plan, unit) == 1 &&
               offsetof(struct pectin_texture_plan, sampler) == 2 && offsetof(struct pectin_texture_plan, wide) == 3 &&
               offsetof(struct pectin_texture_plan, rect) == 4 && offsetof(struct pectin_texture_plan, zero_lod) == 5 &&
               offsetof(struct pectin_texture_plan, quantize) == 6 && offsetof(struct pectin_texture_plan, round) == 7,
               "pectin_texture_plan");
_Static_assert(sizeof(struct pectin_texture_usage) == 80 && _Alignof(struct pectin_texture_usage) == 4 &&
               offsetof(struct pectin_texture_usage, textures) == 0 && offsetof(struct pectin_texture_usage, samplers) == 4 &&
               offsetof(struct pectin_texture_usage, tmu_textures) == 8 &&
               offsetof(struct pectin_texture_usage, tmu_samplers) == 12 &&
               offsetof(struct pectin_texture_usage, pairs) == 16, "pectin_texture_usage");

typedef void (*pectin_texture_visit)(void *, struct pectin_texture_op);
typedef void (*pectin_texture_walk)(nir_shader *, void *, pectin_texture_visit);
struct pectin_texture_usage pectin_texture_scan(nir_shader *, pectin_texture_walk, bool tmu, uint32_t capacity);
uint32_t pectin_texture_unsampled(uint32_t read_mask, uint32_t tmu_textures);
struct pectin_texture_plan pectin_texture_plan(struct pectin_texture_op, const struct fmt_desc *,
                                                struct sampler_key, const struct rp_unit *, uint32_t count,
                                                uint32_t capacity, uint32_t forbidden, bool unbound_zero, bool compute);
nir_def *pectin_tmu_lod(struct pectin_sample_builder, struct sampler_key, nir_def *lod);
nir_def *pectin_tmu_coord(struct pectin_sample_builder, struct sampler_key, nir_def *coord,
                          uint8_t count, nir_def *size, nir_def *lod);

static struct pectin_texture_op
texture_op(const nir_tex_instr *t)
{
   uint8_t op;
   switch (t->op) {
   case nir_texop_tex: op = OP_TEX; break;
   case nir_texop_txl: op = OP_TXL; break;
   case nir_texop_txb:
   case nir_texop_txd: op = OP_FILTERED; break;
   case nir_texop_txf: op = OP_FETCH; break;
   case nir_texop_txf_ms: op = OP_FETCH_MS; break;
   case nir_texop_tg4: op = OP_GATHER; break;
   case nir_texop_txs: op = OP_SIZE; break;
   case nir_texop_query_levels: op = OP_LEVELS; break;
   case nir_texop_lod: op = OP_LOD; break;
   default: op = OP_OTHER; break;
   }
   return (struct pectin_texture_op) {
      .texture = t->texture_index, .sampler = t->sampler_index,
      .op = op, .dimension = sample_dimension(t->sampler_dim),
      .result = t->dest_type == nir_type_float32 ? RESULT_FLOAT :
                t->dest_type == nir_type_int32 || t->dest_type == nir_type_uint32 ? RESULT_INTEGER : RESULT_OTHER,
      .array = t->is_array, .shadow = t->is_shadow,
      .offset = nir_tex_instr_src_index(t, nir_tex_src_offset) >= 0,
      .minimum = nir_tex_instr_src_index(t, nir_tex_src_min_lod) >= 0,
   };
}

static void
walk_textures(nir_shader *s, void *state, pectin_texture_visit visit)
{
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type == nir_instr_type_tex)
               visit(state, texture_op(nir_instr_as_tex(instr)));
         }
      }
   }
}

/* Keep Mesa source rewrites in order. Adding an LOD can relocate all sources
 * and the size query must see the combined unit and final sampler dimension. */
static void
apply_tmu(struct pectin_sample_builder builder, struct lower_ctx *lc, nir_tex_instr *t,
          struct sampler_key key, struct pectin_texture_plan plan)
{
   nir_builder *b = builder.alu.nir;
   const unsigned slot = t->texture_index;
   if (plan.unit == *lc->nunits) {
      lc->units[plan.unit] = (struct rp_unit){ slot, plan.sampler };
      (*lc->nunits)++;
   }
   if (lc->fetches)
      record_fetch(lc->fetches, slot, fetches_base_level(t));
   if (plan.wide)
      *lc->tex32 |= 1u << plan.unit;
   if (plan.rect) {
      const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
      nir_def *coord = t->src[ci].src.ssa;
      if (coord->num_components > 2) {
         nir_def *xy = nir_trim_vector(b, coord, 2);
         if (!xy)
            abort();
         nir_src_rewrite(&t->src[ci].src, xy);
      }
      t->sampler_dim = GLSL_SAMPLER_DIM_RECT;
      t->coord_components = 2;
   }
   if (plan.zero_lod) {
      nir_def *zero = nir_imm_float(b, 0.0f);
      if (!zero)
         abort();
      nir_tex_instr_add_src(t, nir_tex_src_lod, zero);
      t->op = nir_texop_txl;
   }
   t->texture_index = t->sampler_index = plan.unit;
   if (t->op == nir_texop_txf)
      t->backend_flags = plan.unit;
   const int li = t->op == nir_texop_txl ? nir_tex_instr_src_index(t, nir_tex_src_lod) : -1;
   if (plan.quantize && li >= 0) {
      b->cursor = nir_before_instr(&t->instr);
      nir_src_rewrite(&t->src[li].src, pectin_tmu_lod(builder, key, t->src[li].src.ssa));
   }
   if (!plan.round)
      return;
   const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
   if (ci < 0)
      return;
   nir_def *coord = t->src[ci].src.ssa;
   if (coord->num_components < 2 || coord->bit_size != 32)
      return;
   if (coord->num_components > 4) {
      snprintf(lc->err, lc->err_size, "unsupported texture vector shape");
      lc->failed = true;
      return;
   }
   nir_def *size = NULL;
   if (!plan.rect) {
      size = nir_get_texture_size(b, t);
      if (!size)
         abort();
      b->cursor = nir_before_instr(&t->instr);
   }
   nir_def *lod = li < 0 ? NULL : t->src[li].src.ssa;
   nir_src_rewrite(&t->src[ci].src, pectin_tmu_coord(builder, key, coord, coord->num_components, size, lod));
}

#endif
