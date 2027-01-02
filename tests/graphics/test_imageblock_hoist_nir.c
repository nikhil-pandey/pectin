/* Compare imageblock control flow and mailbox layout before coarsening.
 * Keep the original Mesa pass as the independent transformation oracle. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "barrier_reference.inc"
#include "imageblock_hoist_reference.inc"

enum condition {
   INDEX, REVERSE, NOT_EQUAL, INVERT, LOCAL_X, LOCAL_Y, XY_OR, YX_OR, XYZ_OR, ZYX_OR,
   SCALED, REVERSE_MUL, SCALE_ZERO, SCALE_65, SHIFT, SHIFT_7, XY_AND, YX_NE, SAME_AXIS,
   SWIZZLE, CAST8, CAST16, DEEP, NONZERO, UNIFORM, CONDITION_COUNT,
};

enum shape {
   SIMPLE, OTHER_SIDE, TWO_SIDED, SIDE_EFFECT, ESCAPE, NESTED, UNIFORM_OUTER, BARRIER_INSIDE,
   MULTIPLE, INDIRECT, INDIRECT_INSIDE, PARALLEL, IN_LOOP, LOOP_INSIDE, REPEATED, UNGUARDED, ESCAPE_THEN_FLUSH,
   PREDEFINED_MERGE, SHAPE_COUNT,
};

enum context {
   END, PRE_BARRIER, POST_BARRIER, POST_MEMORY, POST_RETURN, NEXT_GUARD, NEXT_FLUSH, CONTEXT_COUNT,
};

static nir_def *
test_condition(nir_builder *b, enum condition kind)
{
   nir_def *tid = nir_load_local_invocation_index(b);
   nir_def *lid = nir_load_local_invocation_id(b);
   nir_def *x = nir_channel(b, lid, 0), *y = nir_channel(b, lid, 1), *z = nir_channel(b, lid, 2);
   nir_def *v = tid;
   switch (kind) {
   case REVERSE: return nir_ieq(b, nir_imm_int(b, 0), tid);
   case NOT_EQUAL: return nir_ine_imm(b, tid, 0);
   case INVERT: return nir_inot(b, nir_ine_imm(b, tid, 0));
   case LOCAL_X: v = x; break;
   case LOCAL_Y: v = y; break;
   case XY_OR: v = nir_ior(b, x, y); break;
   case YX_OR: v = nir_ior(b, y, x); break;
   case XYZ_OR: v = nir_ior(b, nir_ior(b, x, y), z); break;
   case ZYX_OR: v = nir_ior(b, z, nir_ior(b, y, x)); break;
   case SCALED: v = nir_iadd(b, x, nir_imul(b, y, nir_imm_int(b, 64))); break;
   case REVERSE_MUL: v = nir_iadd(b, nir_imul(b, nir_imm_int(b, 3), y), x); break;
   case SCALE_ZERO: v = nir_iadd(b, x, nir_imul(b, y, nir_imm_int(b, 0))); break;
   case SCALE_65: v = nir_iadd(b, x, nir_imul(b, y, nir_imm_int(b, 65))); break;
   case SHIFT: v = nir_iadd(b, x, nir_ishl_imm(b, y, 6)); break;
   case SHIFT_7: v = nir_iadd(b, x, nir_ishl_imm(b, y, 7)); break;
   case XY_AND: return nir_iand(b, nir_ieq_imm(b, x, 0), nir_inot(b, nir_ine_imm(b, y, 0)));
   case YX_NE: return nir_ior(b, nir_ine_imm(b, y, 0), nir_ine_imm(b, x, 0));
   case SAME_AXIS: return nir_iand(b, nir_ieq_imm(b, x, 0), nir_ieq_imm(b, x, 0));
   case SWIZZLE: v = nir_channel(b, nir_vec4(b, z, x, tid, y), 2); break;
   case CAST8: v = nir_u2u32(b, nir_u2u8(b, tid)); break;
   case CAST16: v = nir_i2i32(b, nir_i2i16(b, nir_ior(b, x, y))); break;
   case DEEP:
      for (unsigned i = 0; i < 14; ++i)
         v = nir_mov(b, v);
      break;
   case NONZERO: return nir_ieq_imm(b, tid, 1);
   case UNIFORM: v = nir_channel(b, nir_load_workgroup_id(b), 0); break;
   default: break;
   }
   return nir_ieq_imm(b, v, 0);
}

static void
flush(nir_builder *b, enum shape shape, nir_def *base)
{
   nir_def *slot = shape == INDIRECT ? base : nir_imm_int(b, 2);
   if (shape == INDIRECT_INSIDE)
      slot = nir_load_local_invocation_index(b);
   nir_def *wg = nir_load_workgroup_id(b);
   nir_def *dst = nir_vec4(b, nir_channel(b, wg, 0), nir_channel(b, wg, 1), nir_imm_int(b, 8), nir_imm_int(b, 5));
   nir_image_store(b, slot, dst, nir_imm_int(b, 4), nir_imm_ivec4(b, 2, 3, 0, 0), nir_imm_int(b, 1),
                   .image_dim = GLSL_SAMPLER_DIM_SUBPASS, .format = PIPE_FORMAT_R16G16B16A16_FLOAT,
                   .src_type = nir_type_uint32, .access = shape == PARALLEL ? ACCESS_COHERENT : 0);
}

static void
side_effect(nir_builder *b, nir_def *value)
{
   nir_store_shared(b, value, nir_imm_int(b, 0), .align_mul = 4, .write_mask = 1);
}

static void
guarded(nir_builder *b, nir_def *condition, nir_def *base, enum shape shape)
{
   if (shape == UNGUARDED) {
      flush(b, SIMPLE, base);
      flush(b, SIMPLE, base);
      return;
   }
   if (shape == UNIFORM_OUTER)
      nir_push_if(b, nir_ieq_imm(b, nir_channel(b, nir_load_workgroup_id(b), 1), 0));
   if (shape == IN_LOOP)
      nir_push_loop(b);
   nir_def *other = shape == PREDEFINED_MERGE ? nir_iadd_imm(b, base, 2) : NULL;
   nir_if *guard = nir_push_if(b, condition);
   if (shape == OTHER_SIDE)
      nir_push_else(b, guard);
   if (shape == SIDE_EFFECT)
      side_effect(b, base);
   if (shape == NESTED)
      nir_push_if(b, nir_ieq_imm(b, base, 0));
   if (shape == BARRIER_INSIDE)
      emit_wg_shared_barrier(b);
   if (shape == LOOP_INSIDE)
      nir_push_loop(b);
   const bool escapes = shape == ESCAPE || shape == ESCAPE_THEN_FLUSH;
   nir_def *out = escapes ? nir_iadd_imm(b, base, 2) : NULL;
   flush(b, shape, base);
   if (shape == MULTIPLE)
      flush(b, SIMPLE, base);
   if (shape == LOOP_INSIDE) {
      nir_jump(b, nir_jump_break);
      nir_pop_loop(b, NULL);
   }
   if (shape == NESTED)
      nir_pop_if(b, NULL);
   if (shape == TWO_SIDED) {
      nir_push_else(b, guard);
      side_effect(b, base);
   }
   nir_pop_if(b, guard);
   if (shape == PREDEFINED_MERGE) {
      nir_def *merged = nir_if_phi(b, other, base);
      emit_wg_shared_barrier(b);
      side_effect(b, merged);
   }
   if (escapes) {
      nir_def *merged = nir_if_phi(b, out, base);
      if (shape == ESCAPE_THEN_FLUSH)
         flush(b, SIMPLE, base);
      side_effect(b, merged);
   }
   if (shape == IN_LOOP) {
      nir_jump(b, nir_jump_break);
      nir_pop_loop(b, NULL);
   }
   if (shape == UNIFORM_OUTER)
      nir_pop_if(b, NULL);
}

static nir_shader *
shader(enum condition kind, enum shape shape, enum context context, unsigned shared)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(&g_dev), "hoist");
   b.shader->info.shared_size = shared;
   nir_def *condition = test_condition(&b, kind);
   nir_def *base = nir_load_local_invocation_index(&b);
   if (context == PRE_BARRIER)
      emit_wg_shared_barrier(&b);
   guarded(&b, condition, base, shape);
   if (shape == REPEATED)
      guarded(&b, condition, base, SIDE_EFFECT);
   switch (context) {
   case POST_BARRIER: emit_wg_shared_barrier(&b); break;
   case POST_MEMORY: side_effect(&b, nir_imm_int(&b, 4)); break;
   case POST_RETURN: nir_jump(&b, nir_jump_return); break;
   case NEXT_FLUSH: flush(&b, SIMPLE, base); break;
   case NEXT_GUARD: guarded(&b, condition, base, SIMPLE); break;
   default: break;
   }
   return b.shader;
}

/* The escaped value must remain a leading phi of its original merge
 * block even when both implementations make the same cursor mistake. */
static bool
valid_merge(nir_shader *s)
{
   nir_foreach_block(block, nir_shader_get_entrypoint(s)) {
      nir_phi_instr *phi = nir_first_phi_in_block(block);
      if (!phi)
         continue;
      if (nir_block_num_preds(block) != 2)
         return false;
      nir_foreach_pred(pred, block) {
         nir_phi_src *src = nir_phi_get_src_from_block(phi, pred);
         if (!src || !src->src.ssa)
            return false;
      }
      return true;
   }
   return false;
}

static unsigned cases;
static size_t bytes;

static void
compare(enum condition kind, enum shape shape, enum context context, const uint32_t local[3])
{
   nir_shader *native = shader(kind, shape, context, 256 + cases % 16);
   nir_shader *rust = nir_shader_clone(NULL, native);
   nir_validate_shader(native, "before imageblock hoisting");
   reference_hoist_imageblock_flushes(native, local);
   hoist_imageblock_flushes(rust, local);
   nir_validate_shader(native, "C imageblock hoisting");
   nir_validate_shader(rust, "Rust imageblock hoisting");
   if ((shape == ESCAPE || shape == ESCAPE_THEN_FLUSH || shape == PREDEFINED_MERGE) &&
       (!valid_merge(native) || !valid_merge(rust))) {
      fprintf(stderr, "invalid imageblock merge kind=%u shape=%u context=%u\n", kind, shape, context);
      exit(1);
   }
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, native, false);
   nir_serialize(&b, rust, false);
   if (a.out_of_memory || b.out_of_memory || !a.size || a.size != b.size || memcmp(a.data, b.data, a.size) ||
       native->info.shared_size != rust->info.shared_size) {
      fprintf(stderr, "hoist mismatch kind=%u shape=%u context=%u local=%ux%ux%u shared=%u/%u bytes=%zu/%zu\n",
              kind, shape, context, local[0], local[1], local[2], native->info.shared_size, rust->info.shared_size,
              a.size, b.size);
      exit(1);
   }
   ++cases;
   bytes += a.size;
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(native);
   ralloc_free(rust);
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const uint32_t sizes[][3] = {{32, 1, 1}, {16, 16, 1}, {8, 4, 2}};
   for (unsigned i = 0; i < ARRAY_SIZE(sizes); ++i)
      for (unsigned kind = 0; kind < CONDITION_COUNT; ++kind)
         for (unsigned shape = 0; shape < SHAPE_COUNT; ++shape)
            for (unsigned context = 0; context < CONTEXT_COUNT; ++context)
               compare(kind, shape, context, sizes[i]);
   mf_device_finish(&g_dev);
   printf("Imageblock hoisting matched %u shaders (%zu bytes)\n", cases, bytes);
   return 0;
}
