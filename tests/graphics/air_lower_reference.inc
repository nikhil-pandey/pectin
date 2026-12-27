/* Original arithmetic builders from graphics/compiler/air2nir.c at ca71b5d. */
static bool
starts(const char *s, const char *p)
{
   return !strncmp(s, p, strlen(p));
}

static nir_def *
copy_sign(nir_builder *b, nir_def *mag, nir_def *sgn)
{
   return nir_ior(b, nir_iand_imm(b, mag, 0x7fffffff), nir_iand_imm(b, sgn, 0x80000000ll));
}

/* NIR takes shift counts of 32 bits whatever the size of the value; LLVM's have the value's type.
 * With a 64-bit count, lowering a 64-bit shift compared the count's halves and shifted by count & 31. */
static nir_def *
shift_count(nir_builder *b, nir_def *n)
{
   return n->bit_size == 64 ? nir_u2u32(b, n) : n;   /* V3D's compiler widens 8 and 16 bits itself */
}

/* sinh, cosh, tanh from exp2. Near 0, where the difference of the two exponentials would cancel,
 * sinh and tanh use a polynomial (Cephes tanhf; Taylor for sinh). */
static nir_def *
hyperbolic(nir_builder *b, nir_def *v, char which)
{
   nir_def *x = v->bit_size == 16 ? nir_f2f32(b, v) : v, *d;
   nir_def *ax = nir_fabs(b, x), *z = nir_fmul(b, x, x);
   if (which == 't') {
      nir_def *e = nir_fexp2(b, nir_fmul_imm(b, ax, 2.0 * 1.4426950408889634));
      nir_def *big = nir_fsub_imm(b, 1.0, nir_fdiv(b, nir_imm_floatN_t(b, 2.0, 32), nir_fadd_imm(b, e, 1.0)));
      /* 1 from 10 on: the exponential may overflow to infinity */
      big = copy_sign(b, nir_bcsel(b, nir_fge(b, ax, nir_imm_float(b, 10.0)), nir_imm_floatN_t(b, 1.0, 32), big), x);
      nir_def *p = nir_fadd_imm(b, nir_fmul_imm(b, z, -5.70498872745e-3), 2.06390887954e-2);
      p = nir_fadd_imm(b, nir_fmul(b, p, z), -5.37397155531e-2);
      p = nir_fadd_imm(b, nir_fmul(b, p, z), 1.33314422036e-1);
      p = nir_fadd_imm(b, nir_fmul(b, p, z), -3.33332819422e-1);
      d = nir_bcsel(b, nir_flt(b, ax, nir_imm_float(b, 0.625)), nir_fadd(b, nir_fmul(b, nir_fmul(b, p, z), x), x), big);
   } else {
      /* halves inside the exponent, so that the result overflows no earlier than it must */
      nir_def *k = nir_fmul_imm(b, ax, 1.4426950408889634);
      nir_def *ep = nir_fexp2(b, nir_fadd_imm(b, k, -1.0)), *en = nir_fexp2(b, nir_fsub_imm(b, -1.0, k));
      if (which == 'c') {
         d = nir_fadd(b, ep, en);
      } else {
         nir_def *p = nir_fadd_imm(b, nir_fmul_imm(b, z, 1.0 / 5040.0), 1.0 / 120.0);
         p = nir_fadd_imm(b, nir_fmul(b, p, z), 1.0 / 6.0);
         d = nir_bcsel(b, nir_flt(b, ax, nir_imm_float(b, 1.0)), nir_fadd(b, nir_fmul(b, nir_fmul(b, p, z), x), x),
                       copy_sign(b, nir_fsub(b, ep, en), x));
      }
   }
   return v->bit_size == 16 ? nir_f2f16(b, d) : d;
}

/* Metal's ctz, clz and popcount count within the argument's type and answer that
 * type: ctz(0) and clz(0) are its width. NIR's answer 32 bits, and V3D counts in
 * 32 bits only, so widen a narrow argument and split a 64-bit one. */
static nir_def *
air_bit_op(nir_builder *b, nir_def *x, enum air_bit_kind kind)
{
   const unsigned w = x->bit_size;
   if (w == 64) {
      nir_def *lo = nir_unpack_64_2x32_split_x(b, x);
      nir_def *hi = nir_unpack_64_2x32_split_y(b, x);
      nir_def *r;
      if (kind == AIR_POPCOUNT) {
         r = nir_iadd(b, nir_bit_count(b, lo), nir_bit_count(b, hi));
      } else if (kind == AIR_CLZ) {
         r = nir_bcsel(b, nir_ieq_imm(b, hi, 0),
                       nir_iadd_imm(b, nir_uclz(b, lo), 32), nir_uclz(b, hi));
      } else {
         r = nir_bcsel(b, nir_ieq_imm(b, lo, 0),
                       nir_bcsel(b, nir_ieq_imm(b, hi, 0), nir_imm_int(b, 64),
                                 nir_iadd_imm(b, nir_find_lsb(b, hi), 32)),
                       nir_find_lsb(b, lo));
      }
      return nir_u2u64(b, r);
   }
   nir_def *u = w < 32 ? nir_u2u32(b, x) : x;
   nir_def *r;
   if (kind == AIR_POPCOUNT) {
      r = nir_bit_count(b, u);
   } else if (kind == AIR_CLZ) {
      /* take away the bits above the type; uclz(0) is 32 */
      r = w < 32 ? nir_isub(b, nir_uclz(b, u), nir_imm_int(b, 32 - w)) : nir_uclz(b, u);
   } else {
      /* find_lsb answers -1 for 0; Metal answers the width */
      r = nir_bcsel(b, nir_ieq_imm(b, u, 0), nir_imm_int(b, (int)w), nir_find_lsb(b, u));
   }
   return w < 32 ? nir_u2uN(b, r, w) : r;
}

/* pack_float_to_* / unpack_*_to_float of two 16-bit, 10:10:10:2 and sRGB values (NULL: another one) */
static nir_def *
emit_pack(nir_builder *b, const char *name, nir_def *v)
{
   static const unsigned rgb10a2[4] = { 10, 10, 10, 2 };
   const bool pack = starts(name, "air.pack.");
   name += pack ? 9 : 11;
   v = !pack ? nir_u2u32(b, v) : v->bit_size == 16 ? nir_f2f32(b, v) : v;
   if (!pack && starts(name, "unorm.rgb565."))
      return nir_vec3(b, nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, v, 0, 5)), 1.0 / 31.0),
                      nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, v, 5, 6)), 1.0 / 63.0),
                      nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, v, 11, 5)), 1.0 / 31.0));
   if (starts(name, "snorm2x16."))
      return pack ? nir_pack_snorm_2x16(b, v) : nir_unpack_snorm_2x16(b, v);
   if (starts(name, "unorm2x16."))
      return pack ? nir_pack_unorm_2x16(b, v) : nir_unpack_unorm_2x16(b, v);
   if (starts(name, "unorm.rgb10a2."))
      return pack ? nir_format_pack_uint(b, nir_format_float_to_unorm(b, v, rgb10a2), rgb10a2, 4)
                  : nir_format_unorm_to_float(b, nir_format_unpack_uint(b, v, rgb10a2, 4), rgb10a2);
   if (starts(name, "unorm4x8.srgb.")) {
      nir_def *f = pack ? nir_fsat(b, v) : nir_unpack_unorm_4x8(b, v), *rgb = nir_trim_vector(b, f, 3);
      rgb = pack ? nir_format_linear_to_srgb(b, rgb) : nir_format_srgb_to_linear(b, rgb);
      f = nir_vec4(b, nir_channel(b, rgb, 0), nir_channel(b, rgb, 1), nir_channel(b, rgb, 2), nir_channel(b, f, 3));
      return pack ? nir_pack_unorm_4x8(b, f) : f;
   }
   return NULL;
}

/* With relaxed arithmetic, an optimizer can discard a self-comparison
 * or fold two less-than tests into inequality. Test the IEEE encoding
 * directly to preserve LLVM's unordered predicates on NaNs. */
static nir_def *
fp_unordered(nir_builder *b, nir_def *x, nir_def *y)
{
   const bool half = x->bit_size == 16;
   const unsigned magnitude = half ? 0x7fffu : 0x7fffffffu;
   const unsigned first_nan = half ? 0x7c01u : 0x7f800001u;
   return nir_ior(b, nir_uge_imm(b, nir_iand_imm(b, x, magnitude), first_nan),
                     nir_uge_imm(b, nir_iand_imm(b, y, magnitude), first_nan));
}

/* Keep LLVM's ordered and unordered NaN cases distinct. Exact comparisons
 * prevent NIR from replacing comparison/select with NaN-dropping min/max. */
static nir_def *
fcmp(nir_builder *b, LLVMRealPredicate p, nir_def *x, nir_def *y)
{
   const uint32_t previous_ctrl = b->fp_math_ctrl;
   b->fp_math_ctrl |= nir_fp_exact;
   nir_def *r;
   switch (p) {
   case LLVMRealOEQ: r = nir_feq(b, x, y); break;
   case LLVMRealUEQ:
   case LLVMRealONE:
      r = nir_ior(b, nir_feq(b, x, y), fp_unordered(b, x, y));
      if (p == LLVMRealONE)
         r = nir_inot(b, r);
      break;
   case LLVMRealUNE: r = nir_fneu(b, x, y); break;
   case LLVMRealOLT: r = nir_flt(b, x, y); break;
   case LLVMRealULT: r = nir_inot(b, nir_fge(b, x, y)); break;
   case LLVMRealOGT: r = nir_flt(b, y, x); break;
   case LLVMRealUGT: r = nir_inot(b, nir_fge(b, y, x)); break;
   case LLVMRealOLE: r = nir_fge(b, y, x); break;
   case LLVMRealULE: r = nir_inot(b, nir_flt(b, y, x)); break;
   case LLVMRealOGE: r = nir_fge(b, x, y); break;
   case LLVMRealUGE: r = nir_inot(b, nir_flt(b, x, y)); break;
   case LLVMRealORD: r = nir_inot(b, fp_unordered(b, x, y)); break;
   case LLVMRealUNO: r = fp_unordered(b, x, y); break;
   case LLVMRealPredicateTrue: r = nir_imm_true(b); break;
   case LLVMRealPredicateFalse: r = nir_imm_false(b); break;
   default: r = NULL; break;
   }
   b->fp_math_ctrl = previous_ctrl;
   return r;
}

static nir_def *
icmp(nir_builder *b, LLVMIntPredicate p, nir_def *x, nir_def *y)
{
   switch (p) {
   case LLVMIntEQ:  return nir_ieq(b, x, y);
   case LLVMIntNE:  return nir_ine(b, x, y);
   case LLVMIntSLT: return nir_ilt(b, x, y);
   case LLVMIntSGT: return nir_ilt(b, y, x);
   case LLVMIntSLE: return nir_ige(b, y, x);
   case LLVMIntSGE: return nir_ige(b, x, y);
   case LLVMIntULT: return nir_ult(b, x, y);
   case LLVMIntUGT: return nir_ult(b, y, x);
   case LLVMIntULE: return nir_uge(b, y, x);
   case LLVMIntUGE: return nir_uge(b, x, y);
   default:         return NULL;
   }
}
