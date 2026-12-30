/* Private Mesa texture instruction adapter for graphics-compiler. */
#ifndef PECTIN_MFCS_TMU_H
#define PECTIN_MFCS_TMU_H

#if 0 /* Original normalized tags for texture_op below. */
enum {
   OP_OTHER, OP_TEX, OP_TXL, OP_FILTERED, OP_FETCH, OP_FETCH_MS, OP_GATHER, OP_SIZE, OP_LEVELS, OP_LOD,
};
enum { RESULT_OTHER, RESULT_FLOAT, RESULT_INTEGER };

struct pectin_texture_op {
   uint32_t texture, sampler;
   uint8_t op, dimension, result;
   bool array, shadow, offset, minimum;
};
#endif

struct pectin_texture_op {
   uint32_t texture, sampler, result;
   struct pectin_sample_info sample;
   bool offset, minimum;
};
_Static_assert(nir_type_float32 == 160 && nir_type_int32 == 34 && nir_type_uint32 == 36 &&
               nir_type_int == 2 && nir_type_uint == 4, "texel types");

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

#ifdef PECTIN_COMPILER_COMPARISON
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
#endif

struct pectin_texture_usage {
   uint32_t textures, samplers, tmu_textures, tmu_samplers, pairs[MFCS_MAX_TEXTURES];
};

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_SAMPLERS == 16 && MF_AIR_INLINE_SAMPLER_BASE == 16 &&
               MF_AIR_MAX_INLINE_SAMPLERS == 8 && MF_MAX_DRAW_TEXTURES == 24 && MF_CS_MAX_TEXTURES == 16,
               "texture and sampler slots");
_Static_assert(sizeof(struct rp_unit) == 2 && _Alignof(struct rp_unit) == 1 &&
               offsetof(struct rp_unit, tex) == 0 && offsetof(struct rp_unit, smp) == 1, "rp_unit");
_Static_assert(sizeof(struct pectin_texture_op) == 28 && _Alignof(struct pectin_texture_op) == 4 &&
               offsetof(struct pectin_texture_op, texture) == 0 && offsetof(struct pectin_texture_op, sampler) == 4 &&
               offsetof(struct pectin_texture_op, result) == 8 && offsetof(struct pectin_texture_op, sample) == 12 &&
               offsetof(struct pectin_texture_op, offset) == 24 && offsetof(struct pectin_texture_op, minimum) == 25,
               "pectin_texture_op");
_Static_assert(sizeof(struct pectin_texture_usage) == 80 && _Alignof(struct pectin_texture_usage) == 4 &&
               offsetof(struct pectin_texture_usage, textures) == 0 && offsetof(struct pectin_texture_usage, samplers) == 4 &&
               offsetof(struct pectin_texture_usage, tmu_textures) == 8 &&
               offsetof(struct pectin_texture_usage, tmu_samplers) == 12 &&
               offsetof(struct pectin_texture_usage, pairs) == 16, "pectin_texture_usage");

_Static_assert(sizeof(struct shader_scan) == 32 && _Alignof(struct shader_scan) == 8 &&
               offsetof(struct shader_scan, shader) == 0 && offsetof(struct shader_scan, function) == 8 &&
               offsetof(struct shader_scan, block) == 16 && offsetof(struct shader_scan, instruction) == 24,
               "texture scan cursor");
typedef bool (*pectin_next_texture)(struct shader_scan *, struct pectin_texture_op *);
#ifdef PECTIN_COMPILER_COMPARISON
struct pectin_texture_usage pectin_texture_scan(nir_shader *, pectin_next_texture, bool tmu, uint32_t capacity);
#endif
uint32_t pectin_compute_unsampled(nir_shader *, pectin_next_texture, uint32_t read_mask);
/* The original instruction and all its sources stay linked through this call.
 * Only selected memory reads need the result shape or a sampling descriptor. */
struct pectin_texture_shape {
   uint8_t components, bits;
};

static struct pectin_texture_shape
texture_shape(nir_def *value)
{
   return (struct pectin_texture_shape){ value->num_components, value->bit_size };
}

#if 0 /* Rust decodes the same raw instruction fields for scans and lowering. */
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

/* Rust pulls individual projections from each read-only scan. */
typedef void (*pectin_texture_visit)(void *, struct pectin_texture_op);
typedef void (*pectin_texture_walk)(nir_shader *, void *, pectin_texture_visit);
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

#endif

static struct pectin_texture_op
texture_fields(const nir_tex_instr *t)
{
   return (struct pectin_texture_op){
      .texture = t->texture_index, .sampler = t->sampler_index, .result = t->dest_type,
      .sample = sample_info(t),
      .offset = nir_tex_instr_src_index(t, nir_tex_src_offset) >= 0,
      .minimum = nir_tex_instr_src_index(t, nir_tex_src_min_lod) >= 0,
   };
}

/* Each scan starts at the same immutable shader. The caller discards
 * the cursor on the first false result, including for an empty shader. */
static bool
next_texture(struct shader_scan *scan, struct pectin_texture_op *out)
{
   do {
      nir_instr *instr;
      while ((instr = scan_next_instruction(scan))) {
         if (instr->type == nir_instr_type_tex) {
            *out = texture_fields(nir_instr_as_tex(instr));
            return true;
         }
      }
   } while (scan_next_function(scan));
   return false;
}

#if 0 /* Rust assigns units, tracks fetches and owns the rewrite order. */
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

/* One synchronous Mesa instruction callback. The builder and the linked
 * instruction stay live through replacement. Adding a source can move the
 * array, so look up each source again before rewriting it. */
struct pectin_texture_load {
   struct pectin_texture_op op;
   nir_tex_instr *tex;
   nir_def *coord, *lod, *ms_index;
   uint8_t components;
   bool compute;
};

enum { LOWER_UBO, LOWER_WORKGROUP, LOWER_STORE, LOWER_SUBPASS };
struct pectin_texture_intrinsic {
   nir_intrinsic_instr *intrinsic;
   uint64_t slot, offset;
   struct pectin_texture_shape shape;
   uint8_t kind;
};

struct pectin_texture_write {
   nir_def *coord, *lod, *value;
   uint32_t dimension, base;
   uint8_t bits;
   bool array;
};

struct pectin_texture_ops {
   pectin_sample_reader sample;
   struct pectin_texture_shape (*shape)(nir_def *);
   nir_def *(*bind)(nir_builder *, nir_tex_instr *, uint8_t, bool, nir_def *, nir_def *, bool);
   void (*rewrite)(nir_tex_instr *, bool, nir_def *);
   nir_def *(*size)(nir_builder *, nir_tex_instr *);
   bool (*replace)(nir_builder *, nir_tex_instr *, nir_def *, bool);
   struct pectin_texture_write (*write)(nir_builder *, nir_intrinsic_instr *);
   nir_def *(*convert)(nir_builder *, nir_def *, bool);
   void (*dimensions)(nir_builder *, nir_intrinsic_instr *, const uint32_t *, uint8_t);
   uint8_t (*project)(nir_builder *, nir_instr *, bool, struct pectin_texture_load *, struct pectin_texture_intrinsic *);
   void (*remove)(nir_instr *);
};

static void
texture_rewrite(nir_tex_instr *t, bool lod, nir_def *value)
{
   const int index = nir_tex_instr_src_index(t, lod ? nir_tex_src_lod : nir_tex_src_coord);
   nir_src_rewrite(&t->src[index].src, value);
}

static nir_def *
texture_bind(nir_builder *b, nir_tex_instr *t, uint8_t unit, bool rect, nir_def *xy, nir_def *zero, bool quantize)
{
   if (xy)
      texture_rewrite(t, false, xy);
   if (rect) {
      t->sampler_dim = GLSL_SAMPLER_DIM_RECT;
      t->coord_components = 2;
   }
   if (zero) {
      nir_tex_instr_add_src(t, nir_tex_src_lod, zero);
      t->op = nir_texop_txl;
   }
   t->texture_index = t->sampler_index = unit;
   if (t->op == nir_texop_txf)
      t->backend_flags = unit;
   nir_def *lod = t->op == nir_texop_txl ? nir_get_tex_src(t, nir_tex_src_lod) : NULL;
   if (quantize && lod)
      b->cursor = nir_before_instr(&t->instr);
   return lod;
}

static nir_def *
texture_size(nir_builder *b, nir_tex_instr *t)
{
   nir_def *size = nir_get_texture_size(b, t);
   b->cursor = nir_before_instr(&t->instr);
   return size;
}

static bool
texture_replace(nir_builder *b, nir_tex_instr *t, nir_def *value, bool resize)
{
   if (!value)
      value = nir_imm_zero(b, t->def.num_components, t->def.bit_size);
   if (!value)
      return false;
   if (resize && value->num_components != t->def.num_components)
      value = nir_resize_vector(b, value, t->def.num_components);
   if (value->bit_size != t->def.bit_size)
      value = nir_u2uN(b, value, t->def.bit_size);
   nir_def_rewrite_uses(&t->def, value);
   nir_instr_remove(&t->instr);
   return true;
}

static struct pectin_texture_write
texture_write(nir_builder *b, nir_intrinsic_instr *in)
{
   b->cursor = nir_before_instr(&in->instr);
   nir_def *value = in->src[3].ssa;
   const nir_alu_type base = nir_alu_type_get_base_type(nir_intrinsic_src_type(in));
   return (struct pectin_texture_write){
      .coord = in->src[1].ssa, .lod = in->src[4].ssa, .value = value,
      .bits = value->bit_size, .dimension = nir_intrinsic_image_dim(in),
      .base = base, .array = nir_intrinsic_image_array(in),
   };
}

static nir_def *
texture_convert(nir_builder *b, nir_def *value, bool integer)
{
   return integer ? nir_u2u32(b, value) : nir_f2f32(b, value);
}

static void
texture_dimensions(nir_builder *b, nir_intrinsic_instr *in, const uint32_t *size, uint8_t components)
{
   b->cursor = nir_before_instr(&in->instr);
   nir_def_replace(&in->def, components == 2 ? nir_imm_ivec2(b, (int)size[0], (int)size[1]) :
                   nir_imm_ivec3(b, (int)size[0], (int)size[1], (int)size[2]));
}

enum { PECTIN_TEXTURE_IGNORE, PECTIN_TEXTURE_READ, PECTIN_TEXTURE_INTRINSIC };

static uint8_t
texture_project(nir_builder *b, nir_instr *instr, bool render, struct pectin_texture_load *load,
                struct pectin_texture_intrinsic *intrinsic)
{
   if (instr->type == nir_instr_type_tex) {
      nir_tex_instr *t = nir_instr_as_tex(instr);
      b->cursor = nir_before_instr(instr);
      *load = (struct pectin_texture_load){
         .op = texture_fields(t), .tex = t, .coord = nir_get_tex_src(t, nir_tex_src_coord),
         .lod = nir_get_tex_src(t, nir_tex_src_lod), .ms_index = nir_get_tex_src(t, nir_tex_src_ms_index),
         .components = t->def.num_components, .compute = b->shader->info.stage == MESA_SHADER_COMPUTE,
      };
      return PECTIN_TEXTURE_READ;
   }
   if (instr->type != nir_instr_type_intrinsic)
      return PECTIN_TEXTURE_IGNORE;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   struct pectin_texture_intrinsic input = {.intrinsic = in};
   switch (in->intrinsic) {
   case nir_intrinsic_load_ubo:
      if (!nir_src_is_const(in->src[0]) || !nir_src_is_const(in->src[1]))
         return PECTIN_TEXTURE_IGNORE;
      input.kind = LOWER_UBO;
      input.slot = nir_src_as_uint(in->src[0]);
      input.offset = nir_src_as_uint(in->src[1]);
      input.shape = texture_shape(&in->def);
      break;
   case nir_intrinsic_load_workgroup_size:
      input.kind = LOWER_WORKGROUP;
      input.shape = texture_shape(&in->def);
      break;
   case nir_intrinsic_image_store:
      input.kind = LOWER_STORE;
      /* Render and imageblock stores do not have a constant SSBO slot. */
      if (!render) {
         if (nir_intrinsic_image_dim(in) == GLSL_SAMPLER_DIM_SUBPASS)
            input.kind = LOWER_SUBPASS;
         else
            input.slot = nir_src_as_uint(in->src[0]);
      }
      break;
   default: return PECTIN_TEXTURE_IGNORE;
   }
   *intrinsic = input;
   return PECTIN_TEXTURE_INTRINSIC;
}

static void
texture_remove(nir_instr *instr)
{
   nir_instr_remove(instr);
}

static const struct pectin_texture_ops texture_ops = {
   .sample = sample_sources, .shape = texture_shape, .bind = texture_bind, .rewrite = texture_rewrite,
   .size = texture_size, .replace = texture_replace, .write = texture_write, .convert = texture_convert,
   .dimensions = texture_dimensions,
   .project = texture_project, .remove = texture_remove,
};

_Static_assert(sizeof(struct lower_ctx) == 144 && _Alignof(struct lower_ctx) == 8 &&
               offsetof(struct lower_ctx, tex_fmt) == 0 && offsetof(struct lower_ctx, tex_swz) == 8 &&
               offsetof(struct lower_ctx, smp) == 16 && offsetof(struct lower_ctx, ubo) == 24 &&
               offsetof(struct lower_ctx, unbound_zero) == 25 && offsetof(struct lower_ctx, units) == 32 &&
               offsetof(struct lower_ctx, fetches) == 40 && offsetof(struct lower_ctx, nunits) == 48 &&
               offsetof(struct lower_ctx, tex32) == 56 && offsetof(struct lower_ctx, tmu_forbidden_mask) == 64 &&
               offsetof(struct lower_ctx, max_units) == 68 && offsetof(struct lower_ctx, tex_mem_base) == 72 &&
               offsetof(struct lower_ctx, tex_param_base) == 76 && offsetof(struct lower_ctx, mip_used) == 80 &&
               offsetof(struct lower_ctx, mip_slot_base) == 88 && offsetof(struct lower_ctx, ib_w) == 92 &&
               offsetof(struct lower_ctx, ib_h) == 96 && offsetof(struct lower_ctx, local) == 100 &&
               offsetof(struct lower_ctx, has_ib_flush) == 112 && offsetof(struct lower_ctx, err) == 120 &&
               offsetof(struct lower_ctx, err_size) == 128 && offsetof(struct lower_ctx, failed) == 136,
               "lower_ctx");
_Static_assert(sizeof(struct pectin_texture_shape) == 2 && _Alignof(struct pectin_texture_shape) == 1 &&
               offsetof(struct pectin_texture_shape, components) == 0 && offsetof(struct pectin_texture_shape, bits) == 1,
               "pectin_texture_shape");
_Static_assert(sizeof(struct pectin_texture_load) == 72 && _Alignof(struct pectin_texture_load) == 8 &&
               offsetof(struct pectin_texture_load, op) == 0 && offsetof(struct pectin_texture_load, tex) == 32 &&
               offsetof(struct pectin_texture_load, coord) == 40 && offsetof(struct pectin_texture_load, lod) == 48 &&
               offsetof(struct pectin_texture_load, ms_index) == 56 &&
               offsetof(struct pectin_texture_load, components) == 64 && offsetof(struct pectin_texture_load, compute) == 65,
               "pectin_texture_load");
_Static_assert(sizeof(struct pectin_texture_intrinsic) == 32 && _Alignof(struct pectin_texture_intrinsic) == 8 &&
               offsetof(struct pectin_texture_intrinsic, intrinsic) == 0 && offsetof(struct pectin_texture_intrinsic, slot) == 8 &&
               offsetof(struct pectin_texture_intrinsic, offset) == 16 && offsetof(struct pectin_texture_intrinsic, shape) == 24 &&
               offsetof(struct pectin_texture_intrinsic, kind) == 26, "pectin_texture_intrinsic");
_Static_assert(sizeof(struct pectin_texture_write) == 40 && _Alignof(struct pectin_texture_write) == 8 &&
               offsetof(struct pectin_texture_write, coord) == 0 && offsetof(struct pectin_texture_write, lod) == 8 &&
               offsetof(struct pectin_texture_write, value) == 16 && offsetof(struct pectin_texture_write, dimension) == 24 &&
               offsetof(struct pectin_texture_write, base) == 28 && offsetof(struct pectin_texture_write, bits) == 32 &&
               offsetof(struct pectin_texture_write, array) == 33, "pectin_texture_write");
_Static_assert(sizeof(struct pectin_texture_ops) == 88 && _Alignof(struct pectin_texture_ops) == 8 &&
               offsetof(struct pectin_texture_ops, sample) == 0 && offsetof(struct pectin_texture_ops, shape) == 8 &&
               offsetof(struct pectin_texture_ops, bind) == 16 && offsetof(struct pectin_texture_ops, rewrite) == 24 &&
               offsetof(struct pectin_texture_ops, size) == 32 && offsetof(struct pectin_texture_ops, replace) == 40 &&
               offsetof(struct pectin_texture_ops, write) == 48 && offsetof(struct pectin_texture_ops, convert) == 56 &&
               offsetof(struct pectin_texture_ops, dimensions) == 64 && offsetof(struct pectin_texture_ops, project) == 72 &&
               offsetof(struct pectin_texture_ops, remove) == 80, "pectin_texture_ops");
_Static_assert(MFCS_PARAM_UBO == 31, "texture parameter UBO");

#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_test_lower_instr(struct lower_ctx *, struct pectin_nir_alu, nir_instr *, const struct pectin_texture_ops *);
#endif

#endif
