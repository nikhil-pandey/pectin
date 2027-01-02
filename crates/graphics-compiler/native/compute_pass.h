/* Mesa storage for src/coarsen_ffi. The builder and all instructions
 * belong to the same private variant until the pass finishes. Workgroup
 * accessors adapted from graphics/compiler/mfcs.c at 9dd5442. */
#ifndef PECTIN_COMPUTE_PASS_H
#define PECTIN_COMPUTE_PASS_H

static bool
cs_cleanup_pass(void *shader, uint8_t pass)
{
   nir_shader *s = shader;
   bool progress = false;
   switch (pass) {
   case CS_LOWER_VARS_TO_SSA: NIR_PASS(_, s, nir_lower_vars_to_ssa); break;
   case CS_COPY_PROP: NIR_PASS(progress, s, nir_opt_copy_prop); break;
   case CS_REMOVE_PHIS: NIR_PASS(progress, s, nir_opt_remove_phis); break;
   case CS_CONSTANT_FOLDING: NIR_PASS(progress, s, nir_opt_constant_folding); break;
   case CS_DEAD_CF: NIR_PASS(progress, s, nir_opt_dead_cf); break;
   case CS_DCE: NIR_PASS(progress, s, nir_opt_dce); break;
   case CS_ALGEBRAIC: NIR_PASS(_, s, nir_opt_algebraic); break;
   case CS_CONVERT_TO_LCSSA: nir_convert_to_lcssa(s, true, true); break;
   case CS_DIVERGENCE_ANALYSIS: nir_divergence_analysis(s); break;
   case CS_REMOVE_DEAD_VARIABLES: NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL); break;
   default: abort();
   }
   return progress;
}

/* A single pass borrows the job's workgroup context until all its graph
 * edits have finished. Divergence later uses it on a separate clone. */
static struct wg_context *
cs_workgroup(void *storage, bool entry)
{
   struct variant_context *ctx = storage;
   ctx->scan.workgroup = (struct wg_context){
      .shader = ctx->s, .impl = entry ? nir_shader_get_entrypoint(ctx->s) : NULL,
   };
   return &ctx->scan.workgroup;
}

static void
cs_finish_hoist(void *storage, uint32_t shared)
{
   struct variant_context *ctx = storage;
   ctx->s->info.shared_size = shared;
   nir_progress(true, ctx->scan.workgroup.impl, nir_metadata_none);
}

static void
cs_coarsen_failed(void *storage)
{
   const struct variant_context *ctx = storage;
   const struct variant_key *key = ctx->key;
   snprintf(ctx->lc.err, ctx->lc.err_size, "%s: workgroup coarsening failed (local %ux%ux%u)", ctx->p->name,
            key->local[0], key->local[1], key->local[2]);
}

struct cs_guard {
   nir_builder *builder;
   nir_def *id, *limit;
};
_Static_assert(sizeof(struct cs_guard) == 24 && _Alignof(struct cs_guard) == 8 &&
               offsetof(struct cs_guard, builder) == 0 && offsetof(struct cs_guard, id) == 8 &&
               offsetof(struct cs_guard, limit) == 16, "cs_guard");

static void
cs_begin_guard(void *storage, struct cs_guard *out)
{
   struct wg_context *wg = cs_workgroup(storage, true);
   nir_cf_extract(&wg->extracted, nir_before_impl(wg->impl), nir_after_impl(wg->impl));
   nir_builder *b = &wg->at;
   *b = nir_builder_at(nir_before_impl(wg->impl));
   nir_def *id = nir_load_global_invocation_id(b, 32);
   nir_def *limit = param(b, PARAM_GRID, 3);
   if (!id || !limit)
      abort();
   *out = (struct cs_guard){ b, id, limit };
}

static void
cs_finish_guard(void *storage, nir_def *predicate)
{
   struct variant_context *ctx = storage;
   struct wg_context *wg = &ctx->scan.workgroup;
   nir_push_if(&wg->at, predicate);
   nir_cf_reinsert(&wg->extracted, wg->at.cursor);
   nir_pop_if(&wg->at, NULL);
   nir_progress(true, wg->impl, nir_metadata_none);
}

struct pectin_ib_flush {
   struct pectin_sample_builder builder;
   const struct ib_scalar_ops *scalars;
   nir_def *dst_size, *member, *origin, *lod;
   uint32_t format, physical, width, base, pixel_bytes;
   bool coherent;
};

_Static_assert(sizeof(struct pectin_ib_flush) == 128 && _Alignof(struct pectin_ib_flush) == 8, "pectin_ib_flush");
_Static_assert(offsetof(struct pectin_ib_flush, builder) == 0, "builder");
_Static_assert(offsetof(struct pectin_ib_flush, scalars) == 64, "scalars");
_Static_assert(offsetof(struct pectin_ib_flush, dst_size) == 72, "dst_size");
_Static_assert(offsetof(struct pectin_ib_flush, member) == 80, "member");
_Static_assert(offsetof(struct pectin_ib_flush, origin) == 88, "origin");
_Static_assert(offsetof(struct pectin_ib_flush, lod) == 96, "lod");
_Static_assert(offsetof(struct pectin_ib_flush, format) == 104, "format");
_Static_assert(offsetof(struct pectin_ib_flush, physical) == 108, "physical");
_Static_assert(offsetof(struct pectin_ib_flush, width) == 112, "width");
_Static_assert(offsetof(struct pectin_ib_flush, base) == 116, "base");
_Static_assert(offsetof(struct pectin_ib_flush, pixel_bytes) == 120, "pixel_bytes");
_Static_assert(offsetof(struct pectin_ib_flush, coherent) == 124, "coherent");

/* Mesa exposes these operations inline. The Rust flush builder owns the
 * widening decision, pixel loop and all control flow. */
typedef struct _nir_load_shared_indices ib_shared_indices;
_Static_assert(sizeof(ib_shared_indices) == 20 && _Alignof(ib_shared_indices) == 4 &&
               offsetof(ib_shared_indices, _) == 0 && offsetof(ib_shared_indices, base) == 4 &&
               offsetof(ib_shared_indices, access) == 8 && offsetof(ib_shared_indices, align_mul) == 12 &&
               offsetof(ib_shared_indices, align_offset) == 16, "shared load indices");
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 && offsetof(nir_builder, impl) == 32,
               "imageblock builder");
_Static_assert(sizeof(nir_jump_type) == 4 && nir_jump_break == 3 && nir_jump_return == 0 && sizeof(nir_op) == 4,
               "imageblock operations");
const uint32_t pectin_ib_udiv = nir_op_udiv;
const uint32_t pectin_ib_uge = nir_op_uge;
__typeof__(&_nir_build_load_shared) const pectin_ib_load = _nir_build_load_shared;
#define IB_INLINE(name) __typeof__(&nir_##name) const pectin_ib_##name = nir_##name
IB_INLINE(load_local_invocation_index);
IB_INLINE(f2f32);
IB_INLINE(u2u32);
IB_INLINE(pad_vec4);
IB_INLINE(store_var);
IB_INLINE(load_var);
IB_INLINE(jump);
#undef IB_INLINE

/* The Rust pass collects all original stores before emitting replacements. */
static const struct lower_ctx *
cs_begin_flushes(void *storage)
{
   struct variant_context *ctx = storage;
   nir_block *block = nir_start_block(nir_shader_get_entrypoint(ctx->s));
   ctx->scan.walk = (struct shader_scan){ .block = block, .instruction = nir_block_first_instr(block) };
   return &ctx->lc;
}

static nir_intrinsic_instr *
cs_next_flush(void *storage)
{
   struct variant_context *ctx = storage;
   nir_instr *instr;
   while ((instr = scan_next_instruction(&ctx->scan.walk))) {
      if (is_ib_flush(instr))
         return nir_instr_as_intrinsic(instr);
   }
   return NULL;
}

static uint32_t
cs_flush_slot(nir_intrinsic_instr *in)
{
   return nir_src_as_uint(in->src[0]);
}

static void
cs_flush_input(void *storage, nir_intrinsic_instr *in, const struct fmt_desc *format, uint32_t slot,
               uint32_t physical, struct pectin_ib_flush *out)
{
   struct variant_context *ctx = storage;
   nir_builder *b = &ctx->scan.workgroup.at;
   *b = nir_builder_at(nir_before_instr(&in->instr));
   *out = (struct pectin_ib_flush){
      .builder = sample_builder(b, &ctx->lc, format, slot),
      .scalars = &ib_scalars,
      .dst_size = in->src[1].ssa, .member = in->src[2].ssa,
      .origin = in->src[3].ssa, .lod = in->src[4].ssa,
      .format = nir_intrinsic_format(in),
      .physical = physical, .width = ctx->lc.ib_w,
      .base = ctx->p->info.imageblock_shared_base, .pixel_bytes = ctx->p->info.imageblock_pixel_bytes,
      .coherent = is_parallel_ib_flush(&in->instr),
   };
}

static void
cs_remove_flush(nir_intrinsic_instr *in)
{
   nir_instr_remove(&in->instr);
}

static void
cs_finish_flushes(void *storage)
{
   struct variant_context *ctx = storage;
   nir_progress(true, nir_shader_get_entrypoint(ctx->s), nir_metadata_none);
}

struct pectin_cs_passes {
   const struct wg_operations *workgroup;
   const struct ib_hoist_ops *hoisting;
   struct wg_context *(*context)(void *, bool);
   void (*finish_hoist)(void *, uint32_t);
   void (*coarsen_failed)(void *);
   void (*guard)(void *, struct cs_guard *);
   void (*finish_guard)(void *, nir_def *);
   const struct lower_ctx *(*flushes)(void *);
   nir_intrinsic_instr *(*next)(void *);
   uint32_t (*slot)(nir_intrinsic_instr *);
   void (*input)(void *, nir_intrinsic_instr *, const struct fmt_desc *, uint32_t, uint32_t, struct pectin_ib_flush *);
   void (*remove)(nir_intrinsic_instr *);
   void (*finish_flushes)(void *);
};

_Static_assert(sizeof(struct pectin_cs_passes) == 104 && _Alignof(struct pectin_cs_passes) == 8 &&
               offsetof(struct pectin_cs_passes, workgroup) == 0 && offsetof(struct pectin_cs_passes, hoisting) == 8 &&
               offsetof(struct pectin_cs_passes, context) == 16 && offsetof(struct pectin_cs_passes, finish_hoist) == 24 &&
               offsetof(struct pectin_cs_passes, coarsen_failed) == 32 && offsetof(struct pectin_cs_passes, guard) == 40 &&
               offsetof(struct pectin_cs_passes, finish_guard) == 48 && offsetof(struct pectin_cs_passes, flushes) == 56 &&
               offsetof(struct pectin_cs_passes, next) == 64 && offsetof(struct pectin_cs_passes, slot) == 72 &&
               offsetof(struct pectin_cs_passes, input) == 80 && offsetof(struct pectin_cs_passes, remove) == 88 &&
               offsetof(struct pectin_cs_passes, finish_flushes) == 96,
               "pectin_cs_passes");

static const struct pectin_cs_passes cs_passes = {
   .workgroup = &wg_ops, .hoisting = &hoist_ops, .context = cs_workgroup, .finish_hoist = cs_finish_hoist,
   .coarsen_failed = cs_coarsen_failed, .guard = cs_begin_guard, .finish_guard = cs_finish_guard,
   .flushes = cs_begin_flushes, .next = cs_next_flush, .slot = cs_flush_slot, .input = cs_flush_input,
   .remove = cs_remove_flush, .finish_flushes = cs_finish_flushes,
};

_Static_assert(CS_PARAM_TG == 4384 && MFCS_PARAM_UBO == 31 && MFCS_MAX_TG_BUFFERS == 31,
               "threadgroup parameter layout");

struct cs_shared_access {
   nir_def *value;
   uint32_t base, alignment, offset;
   bool full, store;
};

static bool
cs_shared_access(nir_instr *instr, struct cs_shared_access *access)
{
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   bool store = in->intrinsic == nir_intrinsic_store_shared;
   if (!store && in->intrinsic != nir_intrinsic_load_shared)
      return false;
   nir_def *value = store ? in->src[0].ssa : &in->def;
   *access = (struct cs_shared_access){
      .value = value, .base = nir_intrinsic_base(in),
      .alignment = nir_intrinsic_align_mul(in), .offset = nir_intrinsic_align_offset(in),
      .full = !store || nir_intrinsic_write_mask(in) == nir_component_mask(value->num_components),
      .store = store,
   };
   return true;
}

static nir_def *
cs_local_id(nir_builder *b)
{
   return nir_load_local_invocation_id(b);
}

static bool
cs_ubo_constants(nir_instr *instr, uint64_t *slot, uint64_t *offset)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (!nir_src_is_const(in->src[0]) || !nir_src_is_const(in->src[1]))
      return false;
   *slot = nir_src_as_uint(in->src[0]);
   *offset = nir_src_as_uint(in->src[1]);
   return true;
}

static nir_def *
cs_offset_constants(nir_builder *b, const uint32_t *offsets, uint32_t components)
{
   nir_def *values[NIR_MAX_VEC_COMPONENTS];
   for (uint32_t i = 0; i < components; ++i)
      values[i] = nir_imm_int(b, (int)offsets[i]);
   return nir_vec(b, values, components);
}

static nir_def *
cs_load_words(nir_builder *b, nir_instr *instr, uint32_t words)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   return nir_load_shared(b, words, 32, in->src[0].ssa, .base = nir_intrinsic_base(in),
                          .align_mul = nir_intrinsic_align_mul(in), .align_offset = nir_intrinsic_align_offset(in));
}

static void
cs_store_words(nir_builder *b, nir_instr *instr, nir_def *packed)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   nir_store_shared(b, packed, in->src[1].ssa, .base = nir_intrinsic_base(in),
                    .write_mask = nir_component_mask(packed->num_components),
                    .align_mul = nir_intrinsic_align_mul(in), .align_offset = nir_intrinsic_align_offset(in));
   nir_instr_remove(instr);
}

static void
cs_report_offset(void *job)
{
   struct variant_context *ctx = job;
   snprintf(ctx->lc.err, ctx->lc.err_size, "%s: a threadgroup buffer offset was not resolved", ctx->p->name);
}

struct cs_instruction_ops {
   const struct wg_operations *wg;
   void (*before)(nir_builder *, nir_instr *);
   nir_def *(*local)(nir_builder *);
   bool (*constants)(nir_instr *, uint64_t *, uint64_t *);
   nir_def *(*offsets)(nir_builder *, const uint32_t *, uint32_t);
   void (*unresolved)(void *);
   bool (*shared)(nir_instr *, struct cs_shared_access *);
   nir_def *(*load)(nir_builder *, nir_instr *, uint32_t);
   void (*store)(nir_builder *, nir_instr *, nir_def *);
};
static const struct cs_instruction_ops cs_instructions = {
   .wg = &wg_ops, .before = pectin_nir_before, .local = cs_local_id,
   .constants = cs_ubo_constants, .offsets = cs_offset_constants, .unresolved = cs_report_offset,
   .shared = cs_shared_access, .load = cs_load_words, .store = cs_store_words,
};

_Static_assert(sizeof(struct cs_shared_access) == 24 && _Alignof(struct cs_shared_access) == 8 &&
               offsetof(struct cs_shared_access, value) == 0 && offsetof(struct cs_shared_access, base) == 8 &&
               offsetof(struct cs_shared_access, alignment) == 12 && offsetof(struct cs_shared_access, offset) == 16 &&
               offsetof(struct cs_shared_access, full) == 20 && offsetof(struct cs_shared_access, store) == 21,
               "cs_shared_access");
_Static_assert(sizeof(struct cs_instruction_ops) == 72 && _Alignof(struct cs_instruction_ops) == 8 &&
               offsetof(struct cs_instruction_ops, wg) == 0 && offsetof(struct cs_instruction_ops, before) == 8 &&
               offsetof(struct cs_instruction_ops, local) == 16 && offsetof(struct cs_instruction_ops, constants) == 24 &&
               offsetof(struct cs_instruction_ops, offsets) == 32 && offsetof(struct cs_instruction_ops, unresolved) == 40 &&
               offsetof(struct cs_instruction_ops, shared) == 48 && offsetof(struct cs_instruction_ops, load) == 56 &&
               offsetof(struct cs_instruction_ops, store) == 64, "cs_instruction_ops");

#endif
