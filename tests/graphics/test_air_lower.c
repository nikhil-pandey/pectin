/* Check AIR lowering before Mesa optimization can hide differences. */
#define PECTIN_AIR_POINTER_TEST
#include "air_lower.h"
#include "air_math.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_format_convert.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "air_lower_reference.inc"

enum operation {
   SHIFT, COUNT, HYPERBOLIC, PACK, FCMP, ICMP, CONVERT, INTRINSIC,
   BINARY, UNARY, BITCAST, ELEMENT, SHUFFLE,
   POINTER_COMPARE, POINTER_SELECT, POINTER_PHI,
};

struct probe {
   enum operation op;
   unsigned bits, width, variant;
   const char *format;
   unsigned count, result_bits;
   bool compared_fast_root, opencl;
   unsigned source_size, dest_size, index_bits;
   bool insert;
   unsigned left, right;
};

static int private_slots[2];
static const struct mf_air_pointer pointers[] = {
   { AV_NULL_PTR, ~0u },
   { AV_PTR_UBO, 1 },
   { AV_PTR_UBO, 1, .nn = true },
   { AV_PTR_SSBO, 1 },
   { AV_PTR_SSBO, 1, .nn = true },
   { AV_PTR_SSBO, 2 },
   { AV_PTR_SSBO, 63 },
   { AV_PTR_SSBO, 64 },
   { AV_PTR_SSBO, 1, .cand = 6 },
   { AV_PTR_SSBO, 1, .cand = 6, .nn = true },
   { AV_PTR_SSBO, 0, .cand = UINT32_MAX },
   { AV_PTR_SHARED, 0 },
   { AV_PTR_PRIV, 0, &private_slots[0] },
   { AV_PTR_PRIV, 0, &private_slots[1] },
   { AV_PTR_GLOBAL, 0 },
   { AV_TEXTURE, ~0u },
   { AV_TEXTURE, 1, .nn = true },
   { AV_SAMPLER, 1 },
};

static struct mf_air_address
address(nir_builder *b, unsigned index, nir_def *offset)
{
   struct mf_air_pointer root = pointers[index];
   return (struct mf_air_address){
      .root = root,
      .offset = is_mem_ptr(root) ? offset : NULL,
      .nn = root.nn ? nir_undef(b, 1, 1) : NULL,
      .which = root.cand ? nir_undef(b, 1, 32) : NULL,
   };
}

static struct blob
build(struct probe p, uint32_t flags, bool rust)
{
   static const nir_shader_compiler_options options = {0};
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, &options, "air_lower");
   b.fp_math_ctrl = flags;
   nir_def *x = nir_undef(&b, p.width, p.bits);
   nir_def *y = nir_undef(&b, p.width, p.bits);
   nir_def *r = NULL;
   const char *error = NULL;
   struct mf_air_address selected = {0};
   switch (p.op) {
   case SHIFT:
      r = rust ? mf_air_shift_count(&b, x) : shift_count(&b, x);
      break;
   case COUNT:
      r = rust ? mf_air_bit_op(&b, x, p.variant) : air_bit_op(&b, x, p.variant);
      break;
   case HYPERBOLIC:
      r = rust ? mf_air_hyperbolic(&b, x, p.variant) : hyperbolic(&b, x, p.variant);
      break;
   case PACK:
      r = rust ? mf_air_pack(&b, p.format, x) : emit_pack(&b, p.format, x);
      break;
   case FCMP:
      r = rust ? mf_air_fcmp(&b, p.variant, x, y) : fcmp(&b, p.variant, x, y);
      break;
   case ICMP:
      r = rust ? mf_air_icmp(&b, p.variant, x, y) : icmp(&b, p.variant, x, y);
      break;
   case CONVERT:
      r = rust ? mf_air_convert(&b, x, p.format[0], p.format[1], p.result_bits)
               : convert(&b, x, p.format[0], p.format[1], p.result_bits);
      break;
   case BINARY:
      r = rust ? mf_air_binary(&b, p.variant, x, y) : binary_instruction(&b, p.variant, x, y);
      break;
   case UNARY:
      r = rust ? mf_air_unary(&b, p.variant, x, p.result_bits)
               : unary_instruction(&b, p.variant, x, p.result_bits);
      break;
   case BITCAST:
      r = rust ? mf_air_bitcast(&b, x, p.count, p.result_bits, p.source_size, p.dest_size)
               : bitcast_instruction(&b, x, p.count, p.result_bits, p.source_size, p.dest_size);
      break;
   case ELEMENT: {
      nir_def *s = p.insert ? nir_undef(&b, 1, p.bits) : NULL;
      nir_def *idx = p.index_bits ? nir_undef(&b, 1, p.index_bits) : NULL;
      r = rust ? mf_air_element(&b, x, s, idx, p.variant)
               : element_instruction(&b, x, s, idx, p.variant);
      break;
   }
   case SHUFFLE: {
      int32_t mask[NIR_MAX_VEC_COMPONENTS];
      for (unsigned i = 0; i < p.count; i++) {
         unsigned lane = (i + p.variant) % (2 * p.width + 1);
         mask[i] = lane == 2 * p.width ? -1 : (int32_t)lane;
      }
      r = rust ? mf_air_shuffle(&b, x, y, mask, p.count, -1)
               : shuffle_instruction(&b, x, y, mask, p.count, -1);
      break;
   }
   case POINTER_COMPARE:
   case POINTER_SELECT:
   case POINTER_PHI: {
      struct mf_air_address left = address(&b, p.left, x), right = address(&b, p.right, y);
      if (p.op == POINTER_COMPARE) {
         error = rust ? mf_air_compare_pointer(&b, p.variant, left, right, &r)
                      : compare_pointer(&b, p.variant, left, right, &r);
      } else if (p.op == POINTER_SELECT) {
         nir_def *cond = nir_undef(&b, 1, 1);
         bool ok = rust ? mf_air_select_pointer(&b, cond, left, right, &selected)
                        : select_pointer(&b, cond, left, right, &selected);
         if (!ok)
            error = "incompatible buffers";
         if (selected.nn)
            nir_inot(&b, selected.nn);
         if (selected.which)
            nir_inot(&b, selected.which);
         r = selected.offset;
      } else {
         nir_variable *v = nir_local_variable_create(b.impl, glsl_uint_type(), "pphi");
         nir_variable *nn = left.root.nn ? nir_local_variable_create(b.impl, glsl_bool_type(), "pphi_nn") : NULL;
         nir_variable *slot = left.root.cand ? nir_local_variable_create(b.impl, glsl_uint_type(), "pphi_which") : NULL;
         error = rust ? mf_air_store_pointer_phi(&b, left.root, right, v, slot, nn)
                      : store_pointer_phi(&b, left.root, right, v, slot, nn);
      }
      break;
   }
   case INTRINSIC: {
      nir_def *args[4] = {x, y};
      if (starts(p.format, "llvm.is.fpclass."))
         args[1] = nir_imm_int(&b, p.variant);
      for (unsigned i = 2; i < p.count && i < 4; i++)
         args[i] = nir_undef(&b, p.width, p.bits);
      const unsigned bits = p.result_bits ? p.result_bits : p.bits;
      r = rust ? mf_air_intrinsic(&b, p.format, args, p.count, bits, p.width, p.variant,
                                  p.compared_fast_root, p.opencl)
               : intrinsic(&b, p.format, args, p.count, bits, p.width, p.variant,
                           p.compared_fast_root, p.opencl);
      break;
   }
   }
   if (b.fp_math_ctrl != flags) {
      fprintf(stderr, "operation %u changed caller FP flags\n", p.op);
      exit(1);
   }
   /* Include the return value in the serialized graph, even for no-op shifts. */
   if (r)
      nir_inot(&b, r);
   nir_validate_shader(b.shader, "air_lower");
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   if (error)
      blob_write_string(&blob, error);
   if (p.op == POINTER_SELECT) {
      blob_write_uint32(&blob, selected.root.kind);
      blob_write_uint32(&blob, selected.root.res);
      blob_write_uint64(&blob, selected.root.cand);
      blob_write_uint8(&blob, selected.root.nn);
      blob_write_uint8(&blob, selected.root.priv == pointers[p.left].priv);
      blob_write_uint8(&blob, selected.root.priv == pointers[p.right].priv);
   }
   ralloc_free(b.shader);
   return blob;
}

static unsigned comparisons;

static void
compare(struct probe p)
{
   static const uint32_t flags[] = { nir_fp_fast_math, nir_fp_preserve_nan | nir_fp_preserve_inf };
   for (unsigned i = 0; i < ARRAY_SIZE(flags); i++) {
      struct blob c = build(p, flags[i], false);
      struct blob rust = build(p, flags[i], true);
      if (c.out_of_memory || rust.out_of_memory || !c.size || c.size != rust.size ||
          memcmp(c.data, rust.data, c.size)) {
         fprintf(stderr, "operation %u %ux%u variant %u %s result bits %u FP flags %x NIR mismatch (%zu vs %zu bytes)\n",
                 p.op, p.width, p.bits, p.variant, p.format ? p.format : "", p.result_bits, flags[i], c.size, rust.size);
         if (p.op >= POINTER_COMPARE)
            fprintf(stderr, "pointer pair %u, %u\n", p.left, p.right);
         exit(1);
      }
      blob_finish(&c);
      blob_finish(&rust);
      comparisons++;
   }
}

static void
compare_instructions(unsigned width, unsigned bits)
{
   const unsigned integers[] = { LLVMAdd, LLVMSub, LLVMMul, LLVMUDiv, LLVMSDiv, LLVMURem, LLVMSRem,
                                 LLVMShl, LLVMLShr, LLVMAShr, LLVMAnd, LLVMOr, LLVMXor };
   const unsigned floats[] = { LLVMFAdd, LLVMFSub, LLVMFMul, LLVMFDiv, LLVMFRem };
   for (unsigned i = 0; i < ARRAY_SIZE(integers); i++)
      if (bits != 1 || integers[i] >= LLVMAnd)
         compare((struct probe){BINARY, bits, width, integers[i]});
   if (bits == 16 || bits == 32) {
      for (unsigned i = 0; i < ARRAY_SIZE(floats); i++)
         compare((struct probe){BINARY, bits, width, floats[i]});
      compare((struct probe){UNARY, bits, width, LLVMFNeg, .result_bits = bits});
      compare((struct probe){UNARY, bits, width, bits == 16 ? LLVMFPExt : LLVMFPTrunc,
                             .result_bits = bits == 16 ? 32 : 16});
   }
   const unsigned sizes[] = {1, 8, 16, 32, 64};
   for (unsigned i = 0; i < ARRAY_SIZE(sizes); i++) {
      unsigned to = sizes[i];
      if (to == 16 || to == 32) {
         compare((struct probe){UNARY, bits, width, LLVMSIToFP, .result_bits = to});
         compare((struct probe){UNARY, bits, width, LLVMUIToFP, .result_bits = to});
      }
      if (bits == 16 || bits == 32) {
         compare((struct probe){UNARY, bits, width, LLVMFPToSI, .result_bits = to});
         compare((struct probe){UNARY, bits, width, LLVMFPToUI, .result_bits = to});
      }
      if (to <= bits)
         compare((struct probe){UNARY, bits, width, LLVMTrunc, .result_bits = to});
      if (to >= bits) {
         compare((struct probe){UNARY, bits, width, LLVMSExt, .result_bits = to});
         compare((struct probe){UNARY, bits, width, LLVMZExt, .result_bits = to});
      }
      unsigned size = width * bits;
      if (bits >= 8 && to >= 8 && size % to == 0 && nir_num_components_valid(size / to))
         compare((struct probe){BITCAST, bits, width, .count = size / to, .result_bits = to,
                                .source_size = size, .dest_size = size});
   }
   for (unsigned insert = 0; insert < 2; insert++) {
      for (unsigned lane = 0; lane < width; lane++)
         compare((struct probe){ELEMENT, bits, width, lane, .insert = insert});
      for (unsigned index_bits = 16; index_bits <= 64; index_bits *= 2)
         compare((struct probe){ELEMENT, bits, width, .index_bits = index_bits, .insert = insert});
   }
   /* Cross the boundary between the input vectors and include undef lanes. */
   for (unsigned lane = 0; lane <= 2 * width; lane++) {
      compare((struct probe){SHUFFLE, bits, width, lane, .count = 1});
      compare((struct probe){SHUFFLE, bits, width, lane, .count = width});
   }
}

static void
compare_intrinsics(unsigned width, unsigned bits)
{
   static const struct { const char *name; unsigned count; } floats[] = {
      {"air.fwidth.", 1}, {"air.dfdx.", 1}, {"air.dfdy.", 1}, {"air.sqrt.", 1},
      {"air.rsqrt.", 1}, {"air.fabs.", 1}, {"air.floor.", 1}, {"air.ceil.", 1},
      {"air.trunc.", 1}, {"air.rint.", 1}, {"air.round.", 1}, {"air.fmod.", 2},
      {"air.fract.", 1}, {"air.log2.", 1}, {"air.exp2.", 1}, {"air.ldexp.", 2},
      {"air.pow.", 2}, {"air.powr.", 2}, {"air.exp.", 1}, {"air.exp10.", 1},
      {"air.log.", 1}, {"air.log10.", 1}, {"air.sin.", 1}, {"air.cos.", 1},
      {"air.atan2.", 2}, {"air.acos.", 1}, {"air.asin.", 1}, {"air.tan.", 1},
      {"air.tanh.", 1}, {"air.sinh.", 1}, {"air.cosh.", 1}, {"air.atanh.", 1},
      {"air.sinpi.", 1}, {"air.cospi.", 1}, {"air.tanpi.", 1}, {"air.atan.", 1},
      {"air.step.", 2}, {"air.fmax.", 2}, {"air.fmin.", 2}, {"air.fmax3.", 3},
      {"air.fmin3.", 3}, {"air.dot.", 2}, {"air.saturate.", 1}, {"air.clamp.", 3},
      {"air.mix.", 3}, {"air.sign.", 1}, {"air.fma.", 3}, {"air.hypot.", 2},
      {"llvm.fmuladd.", 3}, {"llvm.fma.", 3}, {"llvm.fabs.", 1}, {"llvm.copysign.", 2},
      {"llvm.minnum.", 2}, {"llvm.minimum.", 2}, {"llvm.maxnum.", 2}, {"llvm.maximum.", 2},
      {"llvm.floor.", 1}, {"llvm.ceil.", 1}, {"llvm.trunc.", 1}, {"llvm.rint.", 1},
      {"llvm.roundeven.", 1}, {"llvm.sqrt.", 1},
   };
   static const struct { const char *name; unsigned count; } integers[] = {
      {"air.abs.s.", 1}, {"air.max.s.", 2}, {"air.max.u.", 2}, {"air.min.s.", 2},
      {"air.min.u.", 2}, {"air.clamp.s.", 3}, {"air.clamp.u.", 3}, {"air.reverse_bits.", 1},
      {"air.rotate.", 2}, {"air.ctz.", 1}, {"air.clz.", 1}, {"air.popcount.", 1},
      {"llvm.usub.sat.", 2}, {"llvm.uadd.sat.", 2}, {"llvm.umax.", 2}, {"llvm.umin.", 2},
      {"llvm.smax.", 2}, {"llvm.smin.", 2}, {"llvm.abs.", 1}, {"air.add_sat.s.", 2},
   };
   if (bits == 1) {
      compare((struct probe){INTRINSIC, bits, width, .format = "air.any.", .count = 1});
      compare((struct probe){INTRINSIC, bits, width, .format = "air.all.", .count = 1});
      return;
   }
   for (unsigned i = 0; i < ARRAY_SIZE(integers); i++)
      compare((struct probe){INTRINSIC, bits, width, 0, integers[i].name, integers[i].count});
   if (bits != 16 && bits != 32)
      return;
   for (unsigned i = 0; i < ARRAY_SIZE(floats); i++)
      compare((struct probe){INTRINSIC, bits, width, 0, floats[i].name, floats[i].count});
   compare((struct probe){INTRINSIC, bits, width, 0, "air.is_uniform.", 1, 1});
   compare((struct probe){INTRINSIC, bits, width, 0, "air.pow.", 2, .opencl = true});
   static const unsigned masks[] = {0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 0x3ff};
   for (unsigned i = 0; i < ARRAY_SIZE(masks); i++)
      compare((struct probe){INTRINSIC, bits, width, masks[i], "llvm.is.fpclass.", 2, 1});
}

static void
compare_conversions(unsigned width, unsigned from, unsigned to)
{
   static const char *kinds[] = {"ss", "su", "us", "uu", "sf", "uf", "fs", "fu", "ff"};
   for (unsigned i = 0; i < ARRAY_SIZE(kinds); i++) {
      const char *k = kinds[i];
      if ((k[0] == 'f' && from != 16 && from != 32) || (k[1] == 'f' && to != 16 && to != 32))
         continue;
      compare((struct probe){CONVERT, from, width, .format = k, .result_bits = to});
      char name[64];
      snprintf(name, sizeof(name), "air.convert.%c.%c%u.%c.%c%u",
               k[1], k[1] == 'f' ? 'f' : 'i', to, k[0], k[0] == 'f' ? 'f' : 'i', from);
      compare((struct probe){INTRINSIC, from, width, 0, name, 1, to});
   }
}

int main(void)
{
   glsl_type_singleton_init_or_ref();
   for (unsigned i = 0; i < ARRAY_SIZE(pointers); i++) {
      for (unsigned j = 0; j < ARRAY_SIZE(pointers); j++) {
         for (unsigned p = LLVMIntEQ; p <= LLVMIntSLE; p++)
            compare((struct probe){POINTER_COMPARE, 32, 1, p, .left = i, .right = j});
         compare((struct probe){POINTER_SELECT, 32, 1, .left = i, .right = j});
         if (is_mem_ptr(pointers[i]))
            compare((struct probe){POINTER_PHI, 32, 1, .left = i, .right = j});
      }
   }
   static const unsigned widths[] = {1, 2, 3, 4, 8, 16};
   static const unsigned bits[] = {1, 8, 16, 32, 64};
   for (unsigned i = 0; i < ARRAY_SIZE(widths); i++) {
      unsigned width = widths[i];
      for (unsigned j = 0; j < ARRAY_SIZE(bits); j++) {
         unsigned size = bits[j];
         compare_instructions(width, size);
         compare_intrinsics(width, size);
         for (unsigned k = 0; k < ARRAY_SIZE(bits); k++)
            compare_conversions(width, size, bits[k]);
         for (unsigned p = LLVMIntEQ; p <= LLVMIntSLE; p++)
            compare((struct probe){ICMP, size, width, p});
         if (size == 1)
            continue;
         compare((struct probe){SHIFT, size, width});
         for (unsigned op = AIR_CTZ; op <= AIR_POPCOUNT; op++)
            compare((struct probe){COUNT, size, width, op});
         if (size != 16 && size != 32)
            continue;
         for (unsigned p = LLVMRealPredicateFalse; p <= LLVMRealPredicateTrue; p++)
            compare((struct probe){FCMP, size, width, p});
         compare((struct probe){HYPERBOLIC, size, width, 's'});
         compare((struct probe){HYPERBOLIC, size, width, 'c'});
         compare((struct probe){HYPERBOLIC, size, width, 't'});
      }
   }
   compare((struct probe){ICMP, 32, 1, 42});
   compare((struct probe){FCMP, 32, 1, 16});
   /* A narrowed i64 cannot be repacked into a different shape. */
   compare((struct probe){BITCAST, 32, 1, .count = 2, .result_bits = 32, .source_size = 64, .dest_size = 64});
   compare((struct probe){BITCAST, 32, 1, .count = 2, .result_bits = 16, .source_size = 64, .dest_size = 32});
   compare((struct probe){BITCAST, 32, 1, .count = 2, .result_bits = 16, .source_size = 32, .dest_size = 64});

   static const struct { const char *name; unsigned width; } formats[] = {
      {"air.pack.snorm2x16.", 2}, {"air.unpack.snorm2x16.", 1},
      {"air.pack.unorm2x16.", 2}, {"air.unpack.unorm2x16.", 1},
      {"air.pack.unorm.rgb10a2.", 4}, {"air.unpack.unorm.rgb10a2.", 1},
      {"air.pack.unorm4x8.srgb.", 4}, {"air.unpack.unorm4x8.srgb.", 1},
      {"air.unpack.unorm.rgb565.", 1},
      {"air.pack.unknown.", 4}, {"air.unpack.unknown.", 1},
   };
   for (unsigned i = 0; i < ARRAY_SIZE(formats); i++)
      for (unsigned size = 16; size <= 32; size *= 2) {
         compare((struct probe){PACK, size, formats[i].width, .format = formats[i].name});
         compare((struct probe){INTRINSIC, size, formats[i].width, 0, formats[i].name, 1, size});
      }
   for (unsigned size = 16; size <= 32; size *= 2) {
      compare((struct probe){INTRINSIC, size, 3, 0, "air.pack.unorm.rgb565.", 1, 16});
      compare((struct probe){INTRINSIC, size, 4, 0, "air.pack.unorm4x8.", 1, 32});
      compare((struct probe){INTRINSIC, size, 4, 0, "air.pack.snorm4x8.", 1, 32});
      compare((struct probe){INTRINSIC, 32, 1, 0, "air.unpack.unorm4x8.", 1, size});
      compare((struct probe){INTRINSIC, 32, 1, 0, "air.unpack.snorm4x8.", 1, size});
   }
   compare((struct probe){INTRINSIC, 32, 1, 0, "air.sqrt.f32", 1, .compared_fast_root = true});
   compare((struct probe){INTRINSIC, 32, 1, 0, "air.extract_bits.u.i32", 3});
   compare((struct probe){INTRINSIC, 32, 1, 0, "air.mad24.s.i32", 4});
   compare((struct probe){INTRINSIC, 32, 4, 0, "air.convert.s.v4i8.u.v4i32.sat", 1, 8});
   compare((struct probe){INTRINSIC, 32, 4, 0, "air.convert.u.v4i16.f.v4f32.sat", 1, 16});
   static const char *rounding[] = {"rte", "rtp", "rtn", "rtz"};
   for (unsigned i = 0; i < ARRAY_SIZE(rounding); i++) {
      char name[64];
      snprintf(name, sizeof(name), "air.convert.s.i32.f.f32.%s", rounding[i]);
      compare((struct probe){INTRINSIC, 32, 1, 0, name, 1, 32});
   }
   compare((struct probe){INTRINSIC, 32, 1, 0, "air.unsupported.f32", 0});
   compare((struct probe){INTRINSIC, 16, 2, 0, "llvm.unknown.v2f16", 1});
   glsl_type_singleton_decref();
   printf("PASS %u AIR lowering NIR comparisons\n", comparisons);
   return 0;
}
