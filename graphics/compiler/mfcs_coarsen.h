/* Mesa cursor, list and instruction access for the Rust workgroup pass. */
#ifndef PECTIN_MFCS_COARSEN_H
#define PECTIN_MFCS_COARSEN_H

struct wg_context {
   nir_shader *shader;
   nir_function_impl *impl;
   nir_builder body, top, at;
   nir_cf_list extracted;
   nir_block *merge;
   bool pending;
   enum { WG_FULL, WG_BARRIERS, WG_DIVERGENCE } scan;
};

struct wg_shape {
   uint32_t components, bits;
};

_Static_assert(MFCS_MAX_COARSEN_WG == 1024 && V3D_MAX_WG == 256, "workgroup limits");
_Static_assert(sizeof(struct wg_shape) == 8 && _Alignof(struct wg_shape) == 4 &&
               offsetof(struct wg_shape, components) == 0 && offsetof(struct wg_shape, bits) == 4, "wg_shape");

/* nir_instr_remove_v unlinks the instruction without freeing it. The Mesa
 * exec_node_remove implementation clears both links. Check before touching
 * its block or sources, including in release builds without assertions. */
static nir_instr *
wg_attached(nir_instr *i)
{
   if (!i->node.next || !i->node.prev)
      abort();
   return i;
}

_Static_assert(nir_instr_type_alu == 0 && nir_instr_type_intrinsic == 4 && nir_instr_type_load_const == 5 &&
               nir_instr_type_jump == 6 && nir_instr_type_undef == 7 && nir_instr_type_phi == 8,
               "Mesa workgroup instruction types");
_Static_assert(nir_cf_node_if == 1 && nir_cf_node_loop == 2 && nir_jump_return == 0 &&
               SCOPE_NONE == 0 && GLSL_SAMPLER_DIM_SUBPASS == 9, "Mesa workgroup control flow");

static nir_variable *
wg_variable(struct wg_context *ctx, struct wg_shape shape, uint8_t name)
{
   static const char *const names[] = {"coarsen_k", "cs_phi", "cs_phi_slot", "cs_slot"};
   if (name >= ARRAY_SIZE(names))
      abort();
   enum glsl_base_type base;
   switch (shape.bits) {
   case 1:  base = GLSL_TYPE_BOOL; break;
   case 8:  base = GLSL_TYPE_UINT8; break;
   case 16: base = GLSL_TYPE_UINT16; break;
   case 64: base = GLSL_TYPE_UINT64; break;
   default: base = GLSL_TYPE_UINT; break;
   }
   return nir_local_variable_create(ctx->impl, glsl_vector_type(base, shape.components), names[name]);
}

static nir_variable *
wg_deref(nir_instr *i)
{
   if (wg_attached(i)->type != nir_instr_type_intrinsic)
      return NULL;
   nir_intrinsic_op op = nir_instr_as_intrinsic(i)->intrinsic;
   if (op != nir_intrinsic_load_deref && op != nir_intrinsic_store_deref)
      return NULL;
   nir_deref_instr *dr = nir_src_as_deref(nir_instr_as_intrinsic(i)->src[0]);
   return dr && dr->deref_type == nir_deref_type_var ? dr->var : NULL;
}

/* Keep one cursor after the phi run, including when it becomes empty. */
static void
wg_phis(struct wg_context *ctx, nir_cf_node *node, bool header)
{
   if (header && node->type == nir_cf_node_loop) {
      ctx->merge = nir_loop_first_block(nir_cf_node_as_loop(node));
   } else {
      nir_cf_node *next = nir_cf_node_next(node);
      ctx->merge = next && next->type == nir_cf_node_block ? nir_cf_node_as_block(next) : NULL;
   }
   if (ctx->merge)
      ctx->at = nir_builder_at(nir_after_phis(ctx->merge));
}

static nir_def *
wg_first_phi(struct wg_context *ctx)
{
   nir_instr *i = ctx->merge ? nir_block_first_instr(ctx->merge) : NULL;
   return i && i->type == nir_instr_type_phi ? nir_instr_def(i) : NULL;
}

static void
wg_lower_phi(struct wg_context *ctx, nir_variable *var)
{
   nir_def *def = wg_first_phi(ctx);
   if (!def)
      abort();
   nir_phi_instr *phi = nir_instr_as_phi(nir_def_instr(def));
   nir_foreach_phi_src(src, phi) {
      nir_builder b = nir_builder_at(nir_after_block_before_jump(src->pred));
      nir_store_var(&b, var, src->src.ssa, (1u << def->num_components) - 1);
   }
   nir_def *load = nir_load_var(&ctx->at, var);
   if (!load)
      abort();
   nir_def_rewrite_uses(def, load);
   nir_instr_remove(&phi->instr);
}

static nir_def *
wg_load(nir_builder *b, nir_variable *var)
{
   if (var->data.mode != nir_var_function_temp || !glsl_type_is_vector_or_scalar(var->type))
      abort();
   return nir_load_var(b, var);
}

static void
wg_store(nir_builder *b, nir_variable *var, nir_def *value, uint32_t mask)
{
   if (var->data.mode != nir_var_function_temp || !glsl_type_is_vector_or_scalar(var->type) ||
       glsl_get_vector_elements(var->type) != value->num_components ||
       glsl_get_bit_size(var->type) != value->bit_size)
      abort();
   nir_store_var(b, var, value, mask);
}

/* Keep the signatures checked by the C compiler and the slot offsets
 * checked by both consumers. */
#define WG_OPERATIONS(X) \
   X(0, wg_deref, nir_variable *, nir_instr *) \
   X(1, wg_phis, void, struct wg_context *, nir_cf_node *, bool) \
   X(2, wg_first_phi, nir_def *, struct wg_context *) \
   X(3, wg_lower_phi, void, struct wg_context *, nir_variable *) \
   X(4, wg_store, void, nir_builder *, nir_variable *, nir_def *, uint32_t) \
   X(5, wg_variable, nir_variable *, struct wg_context *, struct wg_shape, uint8_t) \
   X(6, wg_load, nir_def *, nir_builder *, nir_variable *)

struct wg_operations {
#define WG_FIELD(index, fn, type, ...) type (*fn)(__VA_ARGS__);
   WG_OPERATIONS(WG_FIELD)
#undef WG_FIELD
};
#define WG_CHECK(index, fn, type, ...) _Static_assert(offsetof(struct wg_operations, fn) == 8 * (index), #fn);
WG_OPERATIONS(WG_CHECK)
#undef WG_CHECK
_Static_assert(sizeof(struct wg_operations) == 7 * 8 && _Alignof(struct wg_operations) == 8, "wg_operations");
static const struct wg_operations wg_ops = {
#define WG_BIND(index, fn, type, ...) .fn = fn,
   WG_OPERATIONS(WG_BIND)
#undef WG_BIND
};
#undef WG_OPERATIONS

#endif
