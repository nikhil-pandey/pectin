/* Mesa storage for src/coarsen_ffi/instructions.rs. The builder and all
 * instructions belong to the same private variant until the pass finishes. */
#ifndef PECTIN_COMPUTE_PASS_H
#define PECTIN_COMPUTE_PASS_H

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

static void
cs_before(nir_builder *b, nir_instr *instr)
{
   b->cursor = nir_before_instr(instr);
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
   .wg = &wg_ops, .before = cs_before, .local = cs_local_id,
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
