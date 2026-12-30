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

struct wg_site {
   nir_instr *instr;
   nir_cf_node *node;
};

struct wg_shape {
   uint32_t components, bits;
};

_Static_assert(MFCS_MAX_COARSEN_WG == 1024 && V3D_MAX_WG == 256, "workgroup limits");
_Static_assert(sizeof(struct wg_site) == 16 && _Alignof(struct wg_site) == 8 &&
               offsetof(struct wg_site, instr) == 0 && offsetof(struct wg_site, node) == 8, "wg_site");
_Static_assert(sizeof(struct wg_shape) == 8 && _Alignof(struct wg_shape) == 4 &&
               offsetof(struct wg_shape, components) == 0 && offsetof(struct wg_shape, bits) == 4, "wg_shape");

#if 0 /* Original tags produced by wg_kind. */
enum {
   WG_OTHER, WG_IF, WG_LOOP, WG_JUMP, WG_PHI, WG_CONSTANT, WG_ALU, WG_BARRIER, WG_FLUSH,
   WG_GROUP_ID, WG_GROUP_COUNT, WG_GROUP_SIZE, WG_UBO, WG_LOCAL_INDEX, WG_LOCAL_ID,
   WG_GLOBAL_ID, WG_SUBGROUP_ID, WG_SUBGROUP_COUNT, WG_LOAD, WG_STORE, WG_UNEVEN_LOOP,
};
#endif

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

static nir_instr *wg_producer(nir_def *d) { return wg_attached(nir_def_instr(d)); }
static nir_def *wg_def(nir_instr *i) { return nir_instr_def(wg_attached(i)); }

#if 0 /* Rust classifies instructions and deferred flushes from one projection. */
static uint8_t
wg_kind(nir_instr *i)
{
   wg_attached(i);
   switch (i->type) {
   case nir_instr_type_jump: return WG_JUMP;
   case nir_instr_type_phi: return WG_PHI;
   case nir_instr_type_load_const:
   case nir_instr_type_undef: return WG_CONSTANT;
   case nir_instr_type_alu: return WG_ALU;
   case nir_instr_type_intrinsic:
      if (is_wg_barrier(i))
         return WG_BARRIER;
      if (is_parallel_ib_flush(i))
         return WG_FLUSH;
      switch (nir_instr_as_intrinsic(i)->intrinsic) {
      case nir_intrinsic_load_workgroup_id: return WG_GROUP_ID;
      case nir_intrinsic_load_num_workgroups: return WG_GROUP_COUNT;
      case nir_intrinsic_load_workgroup_size: return WG_GROUP_SIZE;
      case nir_intrinsic_load_ubo: return WG_UBO;
      case nir_intrinsic_load_local_invocation_index: return WG_LOCAL_INDEX;
      case nir_intrinsic_load_local_invocation_id: return WG_LOCAL_ID;
      case nir_intrinsic_load_global_invocation_id: return WG_GLOBAL_ID;
      case nir_intrinsic_load_subgroup_id: return WG_SUBGROUP_ID;
      case nir_intrinsic_load_num_subgroups: return WG_SUBGROUP_COUNT;
      case nir_intrinsic_load_deref: return WG_LOAD;
      case nir_intrinsic_store_deref: return WG_STORE;
      default: return WG_OTHER;
      }
   default: return WG_OTHER;
   }
}
#endif

/* The type belongs to the instruction or control node identified by wg_site.
 * Read only metadata present on that kind of instruction. Mesa's intrinsic
 * names are static and do not depend on generated opcode numbering. */
struct wg_fields {
   const char *name;
   uint8_t type, scope, dimension, jump;
   bool coherent, fixed, divergent, barriers;
};
_Static_assert(nir_instr_type_alu == 0 && nir_instr_type_intrinsic == 4 && nir_instr_type_load_const == 5 &&
               nir_instr_type_jump == 6 && nir_instr_type_undef == 7 && nir_instr_type_phi == 8,
               "Mesa workgroup instruction types");
_Static_assert(nir_cf_node_if == 1 && nir_cf_node_loop == 2 && nir_jump_return == 0 &&
               SCOPE_NONE == 0 && GLSL_SAMPLER_DIM_SUBPASS == 9, "Mesa workgroup control flow");
_Static_assert(sizeof(struct wg_fields) == 16 && _Alignof(struct wg_fields) == 8 &&
               offsetof(struct wg_fields, name) == 0 && offsetof(struct wg_fields, type) == 8 &&
               offsetof(struct wg_fields, scope) == 9 && offsetof(struct wg_fields, dimension) == 10 &&
               offsetof(struct wg_fields, jump) == 11 && offsetof(struct wg_fields, coherent) == 12 &&
               offsetof(struct wg_fields, fixed) == 13 && offsetof(struct wg_fields, divergent) == 14 &&
               offsetof(struct wg_fields, barriers) == 15, "wg_fields");

static struct wg_fields
wg_instruction(nir_instr *i)
{
   struct wg_fields fields = {.type = wg_attached(i)->type};
   if (i->type == nir_instr_type_jump) {
      fields.jump = nir_instr_as_jump(i)->type;
   } else if (i->type == nir_instr_type_intrinsic) {
      const nir_intrinsic_instr *in = nir_instr_as_intrinsic(i);
      fields.name = nir_intrinsic_infos[in->intrinsic].name;
      if (in->intrinsic == nir_intrinsic_barrier)
         fields.scope = nir_intrinsic_execution_scope(in);
      if (in->intrinsic == nir_intrinsic_image_store) {
         fields.dimension = nir_intrinsic_image_dim(in);
         if (fields.dimension == GLSL_SAMPLER_DIM_SUBPASS) {
            fields.coherent = (nir_intrinsic_access(in) & ACCESS_COHERENT) != 0;
            fields.fixed = !fields.coherent && nir_src_is_const(in->src[0]);
         }
      }
   }
   return fields;
}

#if 0 /* Cleanup ordering now belongs to the Rust workgroup driver. */
static bool
wg_prepare(struct wg_context *ctx)
{
   NIR_PASS(_, ctx->shader, nir_lower_vars_to_ssa);
   NIR_PASS(_, ctx->shader, nir_remove_dead_variables, nir_var_function_temp, NULL);
   ctx->impl = nir_shader_get_entrypoint(ctx->shader);
   return exec_list_is_empty(&ctx->impl->locals);
}

static void
wg_finish(struct wg_context *ctx)
{
   if (ctx->pending)
      abort();
   nir_progress(true, ctx->impl, nir_metadata_none);
   NIR_PASS(_, ctx->shader, nir_opt_dce);
   NIR_PASS(_, ctx->shader, nir_remove_dead_variables, nir_var_function_temp, NULL);
   NIR_PASS(_, ctx->shader, nir_lower_vars_to_ssa);
   NIR_PASS(_, ctx->shader, nir_opt_dce);
   NIR_PASS(_, ctx->shader, nir_remove_dead_variables, nir_var_function_temp, NULL);
}
#endif

static bool
wg_entrypoint(struct wg_context *ctx)
{
   ctx->impl = nir_shader_get_entrypoint(ctx->shader);
   return exec_list_is_empty(&ctx->impl->locals);
}

static void
wg_progress(struct wg_context *ctx)
{
   if (ctx->pending)
      abort();
   nir_progress(true, ctx->impl, nir_metadata_none);
}

/* Borrow only instruction and control-flow identities. Mesa may split and
 * merge basic blocks during extraction, invalidating their identities. */
#if 0 /* The original visitors pushed directly into Rust vectors. */
typedef void (*wg_visit)(void *, struct wg_site, uint8_t);
typedef void (*wg_edge)(void *, nir_src *, nir_def *, struct wg_site);

static void
wg_walk(struct wg_context *ctx, nir_cf_node *parent, bool alternate, void *data, wg_visit visit)
{
   struct exec_list *list = &ctx->impl->body;
   if (parent && parent->type == nir_cf_node_loop) {
      list = &nir_cf_node_as_loop(parent)->body;
   } else if (parent) {
      nir_if *branch = nir_cf_node_as_if(parent);
      list = alternate ? &branch->else_list : &branch->then_list;
   }
   foreach_list_typed(nir_cf_node, node, node, list) {
      if (node->type == nir_cf_node_block) {
         if (ctx->scan == WG_DIVERGENCE)
            continue;
         nir_foreach_instr(i, nir_cf_node_as_block(node)) {
            const uint8_t kind = wg_kind(i);
            if (ctx->scan == WG_FULL || kind == WG_BARRIER || kind == WG_FLUSH || kind == WG_JUMP)
               visit(data, (struct wg_site){.instr = i}, kind);
         }
      } else if (node->type == nir_cf_node_if || node->type == nir_cf_node_loop) {
         uint8_t kind = node->type == nir_cf_node_if ? WG_IF : WG_LOOP;
         if (ctx->scan == WG_DIVERGENCE && kind == WG_LOOP && nir_cf_node_as_loop(node)->divergent_break)
            kind = WG_UNEVEN_LOOP;
         visit(data, (struct wg_site){.node = node}, kind);
      }
   }
}

struct wg_inputs {
   void *data;
   wg_edge visit;
};

static bool
wg_input(nir_src *src, void *data)
{
   struct wg_inputs *inputs = data;
   inputs->visit(inputs->data, src, src->ssa, (struct wg_site){.instr = nir_def_instr(src->ssa)});
   return true;
}

static void
wg_operands(struct wg_site site, void *data, wg_edge visit)
{
   struct wg_inputs inputs = {data, visit};
   if (site.instr)
      nir_foreach_src(wg_attached(site.instr), wg_input, &inputs);
   else if (site.node->type == nir_cf_node_if)
      wg_input(&nir_cf_node_as_if(site.node)->condition, &inputs);
}

static void
wg_uses(nir_def *def, void *data, wg_edge visit)
{
   wg_producer(def);
   nir_foreach_use_including_if(src, def) {
      struct wg_site owner = {0};
      if (nir_src_is_if(src))
         owner.node = &nir_src_use_if(src)->cf_node;
      else
         owner.instr = nir_src_use_instr(src);
      visit(data, src, def, owner);
   }
}

#endif

struct wg_walk_cursor {
   nir_cf_node *node;
   nir_instr *instruction;
};

struct wg_edge_record {
   nir_src *src;
   nir_def *def;
   struct wg_site site;
};

_Static_assert(sizeof(struct wg_walk_cursor) == 16 && _Alignof(struct wg_walk_cursor) == 8 &&
               offsetof(struct wg_walk_cursor, node) == 0 && offsetof(struct wg_walk_cursor, instruction) == 8,
               "wg_walk_cursor");
_Static_assert(sizeof(struct wg_edge_record) == 32 && _Alignof(struct wg_edge_record) == 8 &&
               offsetof(struct wg_edge_record, src) == 0 && offsetof(struct wg_edge_record, def) == 8 &&
               offsetof(struct wg_edge_record, site) == 16, "wg_edge_record");

/* The Rust caller collects a complete list before any graph edits.
 * A block identity is valid only while this read-only cursor is live. */
static bool
wg_next_site(struct wg_context *ctx, nir_cf_node *parent, bool alternate, struct wg_walk_cursor *cursor,
             struct wg_site *site, struct wg_fields *fields)
{
   nir_cf_node *node = cursor->node;
   if (!node) {
      struct exec_list *list = &ctx->impl->body;
      if (parent && parent->type == nir_cf_node_loop) {
         list = &nir_cf_node_as_loop(parent)->body;
      } else if (parent) {
         nir_if *branch = nir_cf_node_as_if(parent);
         list = alternate ? &branch->else_list : &branch->then_list;
      }
      node = exec_node_data(nir_cf_node, exec_list_get_head(list), node);
   } else if (!cursor->instruction) {
      node = nir_cf_node_next(node);
   }
   for (; node; node = nir_cf_node_next(node)) {
      if (node->type == nir_cf_node_block) {
         if (ctx->scan == WG_DIVERGENCE)
            continue;
         nir_instr *i = cursor->instruction ? nir_instr_next(cursor->instruction)
                                            : nir_block_first_instr(nir_cf_node_as_block(node));
         cursor->instruction = NULL;
         if (i) {
            *cursor = (struct wg_walk_cursor){node, i};
            *site = (struct wg_site){.instr = i};
            *fields = wg_instruction(i);
            fields->barriers = ctx->scan == WG_BARRIERS;
            return true;
         }
      } else if (node->type == nir_cf_node_if || node->type == nir_cf_node_loop) {
         *cursor = (struct wg_walk_cursor){.node = node};
         *site = (struct wg_site){.node = node};
         *fields = (struct wg_fields){
            .type = node->type,
            .divergent = ctx->scan == WG_DIVERGENCE && node->type == nir_cf_node_loop &&
                         nir_cf_node_as_loop(node)->divergent_break,
         };
         return true;
      }
   }
   return false;
}

/* nir_foreach_src takes a native callback. Count its inputs first, then
 * write exactly that many edges into the caller's uninitialized storage.
 * No intervening graph mutations or assumptions about maximum arity. */
struct wg_sources {
   struct wg_edge_record *out;
   size_t count, capacity;
};

static bool
wg_collect_src(nir_src *src, void *data)
{
   struct wg_sources *sources = data;
   if (sources->count < sources->capacity)
      sources->out[sources->count] = (struct wg_edge_record){src, src->ssa, {.instr = nir_def_instr(src->ssa)}};
   ++sources->count;
   return true;
}

static size_t
wg_sources(struct wg_site site, struct wg_edge_record *out, size_t capacity)
{
   struct wg_sources sources = {.out = out, .capacity = capacity};
   if (site.instr)
      nir_foreach_src(wg_attached(site.instr), wg_collect_src, &sources);
   else if (site.node->type == nir_cf_node_if)
      wg_collect_src(&nir_cf_node_as_if(site.node)->condition, &sources);
   return sources.count;
}

/* Follow the original use list, including uses in if conditions. */
static bool
wg_next_use(nir_def *def, nir_src *previous, struct wg_edge_record *edge)
{
   if (previous)
      list_validate_iter(&previous->use_link, "use _safe iterator");
   else
      wg_producer(def);
   struct list_head *link = previous ? previous->use_link.next : def->uses.next;
   if (link == &def->uses)
      return false;
   nir_src *src = list_entry(link, nir_src, use_link);
   struct wg_site owner = {0};
   if (nir_src_is_if(src))
      owner.node = &nir_src_use_if(src)->cf_node;
   else
      owner.instr = nir_src_use_instr(src);
   *edge = (struct wg_edge_record){src, def, owner};
   return true;
}

static struct wg_shape
wg_shape(nir_def *def)
{
   wg_producer(def);
   return (struct wg_shape){def->num_components, def->bit_size};
}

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

static nir_cf_node *
wg_node(struct wg_site site)
{
   return site.instr ? &wg_attached(site.instr)->block->cf_node : site.node;
}

/* Two sibling lists of the same if share a parent, so check reachability
 * in the actual list before passing the range to nir_cf_extract. */
static void
wg_check_range(nir_cf_node *first, struct wg_site last)
{
   nir_cf_node *end = wg_node(last);
   for (nir_cf_node *n = first; n; n = nir_cf_node_next(n))
      if (n == end)
         return;
   abort();
}

static nir_cursor
wg_before(struct wg_site site)
{
   return site.instr ? nir_before_instr(wg_attached(site.instr)) : nir_before_cf_node(site.node);
}

static nir_cf_node *
wg_split(nir_cf_node *node, struct wg_site stop)
{
   if (node->type != nir_cf_node_if)
      abort();
   nir_if *branch = nir_cf_node_as_if(node);
   wg_check_range(&nir_if_first_then_block(branch)->cf_node, stop);
   nir_cf_list prefix;
   nir_cf_extract(&prefix, nir_before_cf_list(&branch->then_list), wg_before(stop));
   nir_builder b = nir_builder_at(nir_before_cf_node(node));
   nir_if *copy = nir_push_if(&b, branch->condition.ssa);
   nir_cf_reinsert(&prefix, b.cursor);
   nir_pop_if(&b, NULL);
   return &copy->cf_node;
}

static void
wg_hoist(struct wg_context *ctx, nir_instr *i)
{
   wg_attached(i);
   if (i->type != nir_instr_type_load_const && i->type != nir_instr_type_undef &&
       (i->type != nir_instr_type_intrinsic ||
        (nir_instr_as_intrinsic(i)->intrinsic != nir_intrinsic_load_workgroup_id &&
         nir_instr_as_intrinsic(i)->intrinsic != nir_intrinsic_load_num_workgroups)))
      abort();
   nir_instr_move(nir_before_block(nir_start_block(ctx->impl)), i);
}

static nir_builder *
wg_extract(struct wg_context *ctx, struct wg_site first, struct wg_site last)
{
   if (ctx->pending)
      abort();
   wg_check_range(wg_node(first), last);
   if (first.instr && last.instr && first.instr->block == last.instr->block) {
      nir_instr *i = first.instr;
      while (i && i != last.instr)
         i = nir_instr_next(i);
      if (!i)
         abort();
   }
   ctx->pending = true;
   nir_cursor end = last.instr ? nir_after_instr(last.instr) : nir_after_cf_node(last.node);
   ctx->body = nir_builder_at(nir_cf_extract(&ctx->extracted, wg_before(first), end));
   return &ctx->body;
}

static nir_builder *
wg_reinsert(struct wg_context *ctx, nir_if *guard, nir_def *index)
{
   if (!ctx->pending)
      abort();
   nir_cf_reinsert(&ctx->extracted, ctx->body.cursor);
   ctx->pending = false;
   ctx->top = nir_builder_at(guard ? nir_before_cf_list(&guard->then_list) : nir_after_instr(nir_def_instr(index)));
   return &ctx->top;
}

static nir_builder *
wg_at_entry(struct wg_context *ctx)
{
   ctx->at = nir_builder_at(nir_before_impl(ctx->impl));
   return &ctx->at;
}

static nir_builder *
wg_at_site(struct wg_context *ctx, struct wg_site site)
{
   ctx->at = nir_builder_at(wg_before(site));
   return &ctx->at;
}

static nir_builder *
wg_after_def(struct wg_context *ctx, nir_def *def)
{
   nir_instr *i = wg_producer(def);
   ctx->at = nir_builder_at(i->type == nir_instr_type_phi ? nir_after_phis(i->block) : nir_after_instr(i));
   return &ctx->at;
}

static void wg_break(nir_builder *b) { nir_jump(b, nir_jump_break); }
static void
wg_remove(nir_instr *i)
{
   if (wg_attached(i)->type != nir_instr_type_intrinsic || nir_instr_as_intrinsic(i)->intrinsic != nir_intrinsic_store_deref)
      abort();
   nir_instr_remove(i);
}

static void
wg_replace(nir_def *old, nir_def *value)
{
   nir_instr *i = wg_producer(old);
   wg_producer(value);
   if (i->type != nir_instr_type_intrinsic || old == value ||
       old->num_components != value->num_components || old->bit_size != value->bit_size)
      abort();
   nir_def_replace(old, value);
}

static void
wg_rewrite(nir_src *src, nir_def *value)
{
   if (!nir_src_is_if(src))
      wg_attached(nir_src_use_instr(src));
   wg_producer(value);
   if (src->ssa->num_components != value->num_components || src->ssa->bit_size != value->bit_size)
      abort();
   nir_src_rewrite(src, value);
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

static nir_def *
wg_channel(nir_builder *b, nir_def *value, uint32_t channel)
{
   if (channel >= value->num_components)
      abort();
   return nir_channel(b, value, channel);
}

static nir_def *
wg_convert(nir_builder *b, nir_def *value, uint32_t bits)
{
   if (bits != 8 && bits != 16 && bits != 32 && bits != 64)
      abort();
   return nir_u2uN(b, value, bits);
}

/* Keep the signatures checked by the C compiler and the slot offsets
 * checked by both consumers. */
#define WG_OPERATIONS(X) \
   X(0, wg_entrypoint, bool, struct wg_context *) \
   X(1, wg_progress, void, struct wg_context *) \
   X(2, wg_instruction, struct wg_fields, nir_instr *) \
   X(3, wg_next_site, bool, struct wg_context *, nir_cf_node *, bool, struct wg_walk_cursor *, struct wg_site *, struct wg_fields *) \
   X(4, wg_sources, size_t, struct wg_site, struct wg_edge_record *, size_t) \
   X(5, wg_next_use, bool, nir_def *, nir_src *, struct wg_edge_record *) \
   X(6, wg_def, nir_def *, nir_instr *) \
   X(7, wg_producer, nir_instr *, nir_def *) \
   X(8, wg_shape, struct wg_shape, nir_def *) \
   X(9, wg_deref, nir_variable *, nir_instr *) \
   X(10, wg_phis, void, struct wg_context *, nir_cf_node *, bool) \
   X(11, wg_first_phi, nir_def *, struct wg_context *) \
   X(12, wg_lower_phi, void, struct wg_context *, nir_variable *) \
   X(13, wg_hoist, void, struct wg_context *, nir_instr *) \
   X(14, wg_rewrite, void, nir_src *, nir_def *) \
   X(15, wg_replace, void, nir_def *, nir_def *) \
   X(16, wg_remove, void, nir_instr *) \
   X(17, wg_store, void, nir_builder *, nir_variable *, nir_def *, uint32_t) \
   X(18, nir_pop_if, void, nir_builder *, nir_if *) \
   X(19, nir_pop_loop, void, nir_builder *, nir_loop *) \
   X(20, wg_break, void, nir_builder *) \
   X(21, wg_variable, nir_variable *, struct wg_context *, struct wg_shape, uint8_t) \
   X(22, wg_split, nir_cf_node *, nir_cf_node *, struct wg_site) \
   X(23, wg_extract, nir_builder *, struct wg_context *, struct wg_site, struct wg_site) \
   X(24, wg_reinsert, nir_builder *, struct wg_context *, nir_if *, nir_def *) \
   X(25, wg_at_entry, nir_builder *, struct wg_context *) \
   X(26, wg_at_site, nir_builder *, struct wg_context *, struct wg_site) \
   X(27, wg_after_def, nir_builder *, struct wg_context *, nir_def *) \
   X(28, nir_push_loop, nir_loop *, nir_builder *) \
   X(29, nir_push_if, nir_if *, nir_builder *, nir_def *) \
   X(30, wg_load, nir_def *, nir_builder *, nir_variable *) \
   X(31, nir_undef, nir_def *, nir_builder *, uint32_t, uint32_t) \
   X(32, nir_imm_int, nir_def *, nir_builder *, int) \
   X(33, nir_imm_ivec3, nir_def *, nir_builder *, int, int, int) \
   X(34, nir_load_workgroup_id, nir_def *, nir_builder *) \
   X(35, nir_load_local_invocation_index, nir_def *, nir_builder *) \
   X(36, nir_mov, nir_def *, nir_builder *, nir_def *) \
   X(37, wg_channel, nir_def *, nir_builder *, nir_def *, uint32_t) \
   X(38, nir_vec2, nir_def *, nir_builder *, nir_def *, nir_def *) \
   X(39, nir_vec3, nir_def *, nir_builder *, nir_def *, nir_def *, nir_def *) \
   X(40, nir_vec4, nir_def *, nir_builder *, nir_def *, nir_def *, nir_def *, nir_def *) \
   X(41, nir_pack_32_2x16_split, nir_def *, nir_builder *, nir_def *, nir_def *) \
   X(42, nir_unpack_32_2x16_split_x, nir_def *, nir_builder *, nir_def *) \
   X(43, nir_unpack_32_2x16_split_y, nir_def *, nir_builder *, nir_def *) \
   X(44, wg_convert, nir_def *, nir_builder *, nir_def *, uint32_t) \
   X(45, nir_bcsel, nir_def *, nir_builder *, nir_def *, nir_def *, nir_def *) \
   X(46, nir_ieq_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(47, nir_uge_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(48, nir_ult_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(49, nir_ushr_imm, nir_def *, nir_builder *, nir_def *, uint32_t) \
   X(50, nir_udiv_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(51, nir_umod_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(52, nir_iadd_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(53, nir_imul_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(54, nir_iadd, nir_def *, nir_builder *, nir_def *, nir_def *) \
   X(55, nir_imul, nir_def *, nir_builder *, nir_def *, nir_def *) \
   X(56, nir_ult, nir_def *, nir_builder *, nir_def *, nir_def *) \
   X(57, nir_iand, nir_def *, nir_builder *, nir_def *, nir_def *)

struct wg_operations {
#define WG_FIELD(index, fn, type, ...) type (*fn)(__VA_ARGS__);
   WG_OPERATIONS(WG_FIELD)
#undef WG_FIELD
};
#define WG_CHECK(index, fn, type, ...) _Static_assert(offsetof(struct wg_operations, fn) == 8 * (index), #fn);
WG_OPERATIONS(WG_CHECK)
#undef WG_CHECK
_Static_assert(sizeof(struct wg_operations) == 58 * 8 && _Alignof(struct wg_operations) == 8, "wg_operations");
static const struct wg_operations wg_ops = {
#define WG_BIND(index, fn, type, ...) .fn = fn,
   WG_OPERATIONS(WG_BIND)
#undef WG_BIND
};
#undef WG_OPERATIONS

#ifdef PECTIN_COMPILER_COMPARISON
static bool cs_cleanup_pass(void *, uint8_t);
bool pectin_coarsen(const struct wg_operations *, struct wg_context *, const uint32_t logical[3],
                    void *, bool (*)(void *, uint8_t));
bool pectin_uniform_ssa(const struct wg_operations *, nir_def *);

static bool
coarsen_workgroup(nir_shader *shader, const uint32_t logical[3])
{
   struct wg_context ctx = {.shader = shader};
   return pectin_coarsen(&wg_ops, &ctx, logical, shader, cs_cleanup_pass);
}
#endif

#endif
