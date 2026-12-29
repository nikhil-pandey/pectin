/* Mesa projections and primitive edits for the imageblock hoisting pass.
 * The workgroup reader and ordinary ALU builders come from mfcs_coarsen.h. */
#ifndef PECTIN_MFCS_HOIST_H
#define PECTIN_MFCS_HOIST_H

enum {
   IB_OTHER, IB_LOCAL, IB_INDEX, IB_MOV, IB_CAST8, IB_CAST, IB_VEC,
   IB_MUL, IB_SHL, IB_OR, IB_ADD, IB_NOT, IB_EQ, IB_NE, IB_AND, IB_CONSTANT,
};

struct ib_step {
   nir_def *x, *y;
   uint8_t cx, cy, op, bits;
   uint32_t literal;
};

/* Return the inputs of a single scalar operation, including its swizzles. */
static struct ib_step
ib_step(nir_def *value, uint32_t channel)
{
   struct ib_step step = {0};
   if (channel >= value->num_components)
      return step;
   nir_instr *i = wg_producer(value);
   if (i->type == nir_instr_type_load_const) {
      step.op = IB_CONSTANT;
      step.bits = value->bit_size;
      step.literal = (uint32_t)nir_scalar_as_uint((nir_scalar){.def = value, .comp = channel});
      return step;
   }
   if (i->type == nir_instr_type_intrinsic) {
      nir_intrinsic_op op = nir_instr_as_intrinsic(i)->intrinsic;
      if (op == nir_intrinsic_load_local_invocation_id)
         step.op = IB_LOCAL;
      if (op == nir_intrinsic_load_local_invocation_index)
         step.op = IB_INDEX;
      return step;
   }
   if (i->type != nir_instr_type_alu)
      return step;
   nir_alu_instr *a = nir_instr_as_alu(i);
   switch (a->op) {
   case nir_op_mov: step.op = IB_MOV; break;
   case nir_op_u2u8:
   case nir_op_i2i8: step.op = IB_CAST8; break;
   case nir_op_u2u16:
   case nir_op_i2i16:
   case nir_op_u2u32:
   case nir_op_i2i32: step.op = IB_CAST; break;
   case nir_op_vec2:
   case nir_op_vec3:
   case nir_op_vec4:
      step.op = IB_VEC;
      step.x = a->src[channel].src.ssa;
      step.cx = a->src[channel].swizzle[0];
      return step;
   case nir_op_imul: step.op = IB_MUL; break;
   case nir_op_ishl: step.op = IB_SHL; break;
   case nir_op_ior: step.op = IB_OR; break;
   case nir_op_iadd: step.op = IB_ADD; break;
   case nir_op_inot: step.op = IB_NOT; break;
   case nir_op_ieq: step.op = IB_EQ; break;
   case nir_op_ine: step.op = IB_NE; break;
   case nir_op_iand: step.op = IB_AND; break;
   default: return step;
   }
   step.x = a->src[0].src.ssa;
   step.cx = a->src[0].swizzle[channel];
   if (nir_op_infos[a->op].num_inputs == 2) {
      step.y = a->src[1].src.ssa;
      step.cy = a->src[1].swizzle[channel];
   }
   return step;
}

enum { IB_ORDINARY, IB_NOP, IB_RETURN, IB_FLUSH, IB_INDIRECT_FLUSH };

static uint8_t
ib_detail(nir_instr *i)
{
   wg_attached(i);
   if (is_ib_flush(i))
      return nir_src_is_const(nir_instr_as_intrinsic(i)->src[0]) ? IB_FLUSH : IB_INDIRECT_FLUSH;
   if (i->type == nir_instr_type_intrinsic && nir_instr_as_intrinsic(i)->intrinsic == nir_intrinsic_nop)
      return IB_NOP;
   if (i->type == nir_instr_type_jump && nir_instr_as_jump(i)->type == nir_jump_return)
      return IB_RETURN;
   return IB_ORDINARY;
}

static bool
ib_block_local(nir_instr *i)
{
   nir_def *d = wg_def(i);
   if (d) {
      nir_foreach_use_including_if(src, d) {
         if (nir_src_is_if(src) || nir_src_use_instr(src)->block != i->block)
            return false;
      }
   }
   return true;
}

static void
ib_promote(nir_instr *flush, nir_cf_node *unwrap, bool before, bool after)
{
   if (!is_ib_flush(wg_attached(flush)))
      abort();
   if (unwrap) {
      nir_block *block = flush->block;
      if (block->cf_node.parent != unwrap || unwrap->type != nir_cf_node_if)
         abort();
      nir_cursor cursor = nir_before_cf_node(unwrap);
      nir_foreach_instr_safe(i, block)
         nir_instr_move(cursor, i);
      nir_cf_node_remove(unwrap);
   }
   if (before) {
      nir_builder b = nir_builder_at(nir_before_instr(flush));
      emit_wg_shared_barrier(&b);
   }
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(flush);
   nir_intrinsic_set_access(in, nir_intrinsic_access(in) | ACCESS_COHERENT);
   if (after) {
      nir_builder b = nir_builder_at(nir_after_instr(flush));
      emit_wg_shared_barrier(&b);
   }
}

struct ib_descriptor {
   nir_def *dst, *member, *origin, *lod;
   uint32_t slot, format;
};

static struct ib_descriptor
ib_descriptor(nir_instr *i)
{
   if (ib_detail(i) != IB_FLUSH)
      abort();
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(i);
   return (struct ib_descriptor) {
      in->src[1].ssa, in->src[2].ssa, in->src[3].ssa, in->src[4].ssa,
      nir_src_as_uint(in->src[0]), nir_intrinsic_format(in),
   };
}

static nir_builder *
ib_after_guard(struct wg_context *ctx, nir_cf_node *guard, nir_instr *flush)
{
   if (ib_detail(flush) != IB_FLUSH || guard->type != nir_cf_node_if)
      abort();
   nir_instr_remove(flush);
   /* The mailbox guard must not split merge phis from their predecessors. */
   ctx->at = nir_builder_at(nir_after_cf_node_and_phis(guard));
   return &ctx->at;
}

static void
ib_store_field(nir_builder *b, nir_def *value, nir_def *offset)
{
   nir_store_shared(b, value, offset, .align_mul = 16, .write_mask = (1u << value->num_components) - 1);
}

static nir_def *
ib_load_field(nir_builder *b, nir_def *offset, unsigned count)
{
   return nir_load_shared(b, count, 32, offset, .align_mul = 16);
}

static void
ib_emit_flush(nir_builder *b, nir_def *slot, nir_def *dst, nir_def *member, nir_def *origin, nir_def *lod, uint32_t fmt)
{
   nir_image_store(b, slot, dst, member, origin, lod, .image_dim = GLSL_SAMPLER_DIM_SUBPASS,
                   .format = fmt, .src_type = nir_type_uint32, .access = ACCESS_COHERENT);
}

#define IB_HOIST_OPS(X) \
   X(0, ib_step, struct ib_step, nir_def *, uint32_t) \
   X(1, ib_detail, uint8_t, nir_instr *) \
   X(2, ib_block_local, bool, nir_instr *) \
   X(3, ib_promote, void, nir_instr *, nir_cf_node *, bool, bool) \
   X(4, ib_descriptor, struct ib_descriptor, nir_instr *) \
   X(5, ib_after_guard, nir_builder *, struct wg_context *, nir_cf_node *, nir_instr *) \
   X(6, emit_wg_shared_barrier, void, nir_builder *) \
   X(7, ib_store_field, void, nir_builder *, nir_def *, nir_def *) \
   X(8, ib_load_field, nir_def *, nir_builder *, nir_def *, unsigned) \
   X(9, nir_ine_imm, nir_def *, nir_builder *, nir_def *, uint64_t) \
   X(10, ib_emit_flush, void, nir_builder *, nir_def *, nir_def *, nir_def *, nir_def *, nir_def *, uint32_t)

struct ib_hoist_ops {
#define IB_FIELD(index, fn, type, ...) type (*fn)(__VA_ARGS__);
   IB_HOIST_OPS(IB_FIELD)
#undef IB_FIELD
};
static const struct ib_hoist_ops hoist_ops = {
#define IB_BIND(index, fn, type, ...) .fn = fn,
   IB_HOIST_OPS(IB_BIND)
#undef IB_BIND
};
#define IB_CHECK(index, fn, type, ...) _Static_assert(offsetof(struct ib_hoist_ops, fn) == 8 * (index), #fn);
IB_HOIST_OPS(IB_CHECK)
#undef IB_CHECK
#undef IB_HOIST_OPS
_Static_assert(sizeof(struct ib_hoist_ops) == 11 * 8 && _Alignof(struct ib_hoist_ops) == 8, "ib_hoist_ops");
_Static_assert(sizeof(struct ib_step) == 24 && _Alignof(struct ib_step) == 8 &&
               offsetof(struct ib_step, x) == 0 && offsetof(struct ib_step, y) == 8 &&
               offsetof(struct ib_step, cx) == 16 && offsetof(struct ib_step, cy) == 17 &&
               offsetof(struct ib_step, op) == 18 && offsetof(struct ib_step, bits) == 19 &&
               offsetof(struct ib_step, literal) == 20, "ib_step");
_Static_assert(sizeof(struct ib_descriptor) == 40 && _Alignof(struct ib_descriptor) == 8 &&
               offsetof(struct ib_descriptor, dst) == 0 && offsetof(struct ib_descriptor, member) == 8 &&
               offsetof(struct ib_descriptor, origin) == 16 && offsetof(struct ib_descriptor, lod) == 24 &&
               offsetof(struct ib_descriptor, slot) == 32 && offsetof(struct ib_descriptor, format) == 36,
               "ib_descriptor");

#ifdef PECTIN_COMPILER_COMPARISON
uint32_t pectin_imageblock_hoist(const struct wg_operations *, const struct ib_hoist_ops *,
                                struct wg_context *, const uint32_t local[3], uint32_t shared_size);
#endif

#endif
