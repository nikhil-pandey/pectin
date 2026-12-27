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

/* From graphics/compiler/air2nir.c at 0ba96e3. Supply LLVM query results as
 * arguments and return the computed definition directly, or NULL for a miss. */
/* Numeric conversion between kinds 'f'/'s'/'u' (source k, destination dk)
 * and a destination bit size; bool (1-bit) on either side as Metal does it. */
static nir_def *
convert(nir_builder *b, nir_def *x, char k, char dk, unsigned bits)
{
   if (bits == 1 && x->bit_size == 1)
      return x;
   if (bits == 1)
      return k == 'f' ? nir_fneu(b, x, nir_imm_floatN_t(b, 0, x->bit_size))
                      : nir_ine(b, x, nir_imm_intN_t(b, 0, x->bit_size));
   if (x->bit_size == 1)
      return dk == 'f' ? nir_b2fN(b, x, bits) : nir_b2iN(b, x, bits);
   if (k == 'f')
      return dk == 'f' ? nir_f2fN(b, x, bits) : dk == 's' ? nir_f2iN(b, x, bits) : nir_f2uN(b, x, bits);
   if (dk == 'f')
      return k == 's' ? nir_i2fN(b, x, bits) : nir_u2fN(b, x, bits);
   return k == 's' ? nir_i2iN(b, x, bits) : nir_u2uN(b, x, bits);
}

/* Derivatives work on 32-bit values only: V3D keeps a half in the low 16 bits of a
 * register, and nir_lower_bit_size does not widen the ddx/ddy intrinsics, so FDX/FDY
 * would difference the raw half bit patterns. */
static nir_def *
deriv(nir_builder *b, nir_def *v, bool y)
{
   if (v->bit_size != 16)
      return y ? nir_ddy(b, v) : nir_ddx(b, v);
   nir_def *w = nir_f2f32(b, v);
   return nir_f2f16(b, y ? nir_ddy(b, w) : nir_ddx(b, w));
}

static nir_def *
intrinsic(nir_builder *b, const char *name, nir_def *const *a, unsigned nargs,
          unsigned result_bits, unsigned width, unsigned mask, bool compared_fast_root,
          bool opencl)
{
   nir_def *d = NULL;
   if (starts(name, "air.convert.") && strlen(name) > 16) {
      /* air.convert.<dk>.<dtype>.<sk>.<stype> */
      const char dk = name[12];
      const char *q = strchr(name + 14, '.');
      const char sk = q ? q[1] : 0;
      if ((dk == 'f' || dk == 's' || dk == 'u') && (sk == 'f' || sk == 's' || sk == 'u')) {
         /* OpenCL's have a rounding direction and can clamp */
         const char *round = strstr(name, ".rt");
         const unsigned to = result_bits;
         if (dk != 'f' && sk != 'f' && strstr(name, ".sat")) {
            return mf_air_int_sat(b, a[0], sk == 's', dk == 's', to);
         }
         if (dk != 'f' && sk == 'f' && a[0]->bit_size == 32 && ((round && round[3] != 'z') || strstr(name, ".sat"))) {
            return mf_air_float_to_int(b, a[0], round ? round[3] : 'z', dk == 's', to);
         }
         return convert(b, a[0], sk, dk, result_bits);
      }
   }
   if (starts(name, "air.unpack.unorm4x8.") && !strstr(name, ".srgb.")) {
      d = nir_unpack_unorm_4x8(b, nir_u2u32(b, a[0]));
      if (result_bits == 16)
         d = nir_f2f16(b, d);
      return d;
   }
   if (starts(name, "air.pack.") || starts(name, "air.unpack.")) {
      d = emit_pack(b, name, a[0]);
      if (d) {
         return result_bits == 16 && d->bit_size == 32 && starts(name, "air.unpack.") ? nir_f2f16(b, d) : d;
      }
   }
   if (starts(name, "air.fwidth."))
      d = nir_fadd(b, nir_fabs(b, deriv(b, a[0], false)), nir_fabs(b, deriv(b, a[0], true)));
   else if (starts(name, "air.sqrt.")) {
      d = nir_fsqrt(b, a[0]);
      if (compared_fast_root) {
         /* V3D lowers sqrt to rcp(rsqrt(x)). For integer n in [1,4096],
          * n*n is exactly representable in fp32, so equality proves the
          * exact root. Preserve the normal result for every other input. */
         nir_def *c = nir_fmin(b, nir_fmax(b, d, nir_imm_float(b, 1.0f)), nir_imm_float(b, 4096.0f));
         nir_def *n = nir_fround_even(b, c);
         d = nir_bcsel(b, nir_feq(b, nir_fmul(b, n, n), a[0]), n, d);
      }
   } else if (starts(name, "air.rsqrt."))
      d = nir_frsq(b, a[0]);
   else if (starts(name, "air.fabs."))
      d = nir_fabs(b, a[0]);
   else if (starts(name, "air.abs.s."))
      d = nir_iabs(b, a[0]);
   else if (starts(name, "air.max.s."))
      d = nir_imax(b, a[0], a[1]);
   else if (starts(name, "air.max.u."))
      d = nir_umax(b, a[0], a[1]);
   else if (starts(name, "air.min.s."))
      d = nir_imin(b, a[0], a[1]);
   else if (starts(name, "air.min.u."))
      d = nir_umin(b, a[0], a[1]);
   else if (starts(name, "air.clamp.s."))
      d = nir_imin(b, nir_imax(b, a[0], a[1]), a[2]);
   else if (starts(name, "air.clamp.u."))
      d = nir_umin(b, nir_umax(b, a[0], a[1]), a[2]);
   else if (starts(name, "air.pack.unorm4x8."))
      d = nir_pack_unorm_4x8(b, a[0]->bit_size == 16 ? nir_f2f32(b, a[0]) : a[0]);
   else if (starts(name, "air.pack.unorm.rgb565.")) {
      /* pack_{float,half}_to_unorm565: x in bits 4:0, y 10:5, z 15:11, each
       * saturated and rounded to nearest (measured on the M5 Max: host-verify/pack565) */
      static const unsigned bits565[3] = { 5, 6, 5 };
      nir_def *f = a[0]->bit_size == 16 ? nir_f2f32(b, a[0]) : a[0];
      nir_def *u = nir_format_float_to_unorm(b, nir_trim_vector(b, f, 3), bits565);
      d = nir_u2u16(b, nir_format_pack_uint(b, u, bits565, 3));
   } else if (starts(name, "air.pack.snorm4x8."))
      d = nir_pack_snorm_4x8(b, a[0]->bit_size == 16 ? nir_f2f32(b, a[0]) : a[0]);
   else if (starts(name, "air.unpack.snorm4x8.")) {
      d = nir_unpack_snorm_4x8(b, nir_u2u32(b, a[0]));
      if (result_bits == 16)
         d = nir_f2f16(b, d);
   } else if (!strcmp(name, "air.extract_bits.u.i32")) {
      d = nir_ubitfield_extract(b, a[0], a[1], a[2]);
   } else if (starts(name, "air.reverse_bits.")) {
      if (a[0]->bit_size == 32) {
         d = nir_bitfield_reverse(b, a[0]);
      } else if (a[0]->bit_size == 16) {
         d = nir_u2u16(b, nir_ushr_imm(b, nir_bitfield_reverse(b, nir_u2u32(b, a[0])), 16));
      } else if (a[0]->bit_size == 8) {
         d = nir_u2u8(b, nir_ushr_imm(b, nir_bitfield_reverse(b, nir_u2u32(b, a[0])), 24));
      } else {
         return NULL;
      }
   } else if (starts(name, "air.rotate.")) {
      /* Metal rotate(v, i): bitwise rotate left by (i mod bit_size) */
      const unsigned bits = a[0]->bit_size;
      nir_def *sh = nir_iand_imm(b, shift_count(b, a[1]), (int64_t)(bits - 1));
      nir_def *rsh = nir_iand_imm(b, nir_ineg(b, sh), (int64_t)(bits - 1));
      d = nir_ior(b, nir_ishl(b, a[0], sh), nir_ushr(b, a[0], rsh));
   } else if (starts(name, "air.ctz."))
      d = air_bit_op(b, a[0], AIR_CTZ);
   else if (starts(name, "air.clz."))
      d = air_bit_op(b, a[0], AIR_CLZ);
   else if (starts(name, "air.popcount."))
      d = air_bit_op(b, a[0], AIR_POPCOUNT);
   else if (starts(name, "air.floor."))
      d = nir_ffloor(b, a[0]);
   else if (starts(name, "air.ceil."))
      d = nir_fceil(b, a[0]);
   else if (starts(name, "air.trunc."))
      d = nir_ftrunc(b, a[0]);
   else if (starts(name, "air.rint."))
      d = nir_fround_even(b, a[0]);
   else if (starts(name, "air.round.")) {
      /* Metal round(): halfway cases round away from zero (exact for f16 & f32,
       * avoids the 0.49999997 + 0.5 rounding-up pitfall). A zero result is +0.0. */
      nir_def *x = a[0];
      nir_def *t = nir_ftrunc(b, x);
      nir_def *rem = nir_fabs(b, nir_fsub(b, x, t));
      nir_def *half = nir_imm_floatN_t(b, 0.5, x->bit_size);
      nir_def *one = nir_imm_floatN_t(b, 1.0, x->bit_size);
      const uint64_t sign_bit = 1ull << (x->bit_size - 1);
      nir_def *signed_one = nir_ior(b, one, nir_iand_imm(b, x, (int64_t)sign_bit));
      d = nir_fadd(b, t, nir_bcsel(b, nir_fge(b, rem, half), signed_one, nir_imm_floatN_t(b, 0.0, x->bit_size)));
   } else if (starts(name, "air.fmod."))
      /* Metal fmod(x, y) = x - y * trunc(x / y) (preserves sign of x) */
      d = nir_fsub(b, a[0], nir_fmul(b, a[1], nir_ftrunc(b, nir_fdiv(b, a[0], a[1]))));
   else if (starts(name, "air.fract."))
      d = nir_ffract(b, a[0]);
   else if (starts(name, "air.log2."))
      d = nir_flog2(b, a[0]);
   else if (starts(name, "air.exp2."))
      d = nir_fexp2(b, a[0]);
   else if (starts(name, "air.ldexp."))
      d = nir_ldexp(b, a[0], nir_i2i32(b, a[1]));
   else if (opencl && starts(name, "air.pow."))
      d = mf_air_math(b, "pow", a, 2, false);
   else if (starts(name, "air.pow.") || starts(name, "air.powr."))
      d = nir_fpow(b, a[0], a[1]);
   else if (starts(name, "air.exp."))
      d = nir_fexp2(b, nir_fmul_imm(b, a[0], 1.4426950408889634));
   else if (starts(name, "air.exp10."))
      d = nir_fexp2(b, nir_fmul_imm(b, a[0], 3.321928094887362));
   else if (starts(name, "air.log."))
      d = nir_fmul_imm(b, nir_flog2(b, a[0]), 0.6931471805599453);
   else if (starts(name, "air.log10."))
      d = nir_fmul_imm(b, nir_flog2(b, a[0]), 0.30102999566398120);
   else if (starts(name, "llvm.is.fpclass.")) {
      /* test mask: 0 sNaN, 1 qNaN, 2 -inf, 3 -normal, 4 -subnormal, 5 -0, 6 +0, 7 +subnormal, 8 +normal, 9 +inf */
      const unsigned bs = a[0]->bit_size, mb = bs == 16 ? 10 : 23, eb = bs == 16 ? 5 : 8;
      nir_def *x = a[0];
      nir_def *e = nir_iand_imm(b, nir_ushr_imm(b, x, mb), (1 << eb) - 1);
      nir_def *m = nir_iand_imm(b, x, (1ll << mb) - 1);
      nir_def *neg = nir_ine_imm(b, nir_ushr_imm(b, x, bs - 1), 0);
      nir_def *emax = nir_ieq_imm(b, e, (1 << eb) - 1), *ezero = nir_ieq_imm(b, e, 0);
      nir_def *mzero = nir_ieq_imm(b, m, 0);
      nir_def *nan = nir_iand(b, emax, nir_inot(b, mzero));
      nir_def *qbit = nir_ine_imm(b, nir_iand_imm(b, m, 1ll << (mb - 1)), 0);
      nir_def *cls[10] = {
         nir_iand(b, nan, nir_inot(b, qbit)), nir_iand(b, nan, qbit),
         nir_iand(b, neg, nir_iand(b, emax, mzero)),
         nir_iand(b, neg, nir_inot(b, nir_ior(b, emax, ezero))),
         nir_iand(b, neg, nir_iand(b, ezero, nir_inot(b, mzero))),
         nir_iand(b, neg, nir_iand(b, ezero, mzero)),
         nir_iand(b, nir_inot(b, neg), nir_iand(b, ezero, mzero)),
         nir_iand(b, nir_inot(b, neg), nir_iand(b, ezero, nir_inot(b, mzero))),
         nir_iand(b, nir_inot(b, neg), nir_inot(b, nir_ior(b, emax, ezero))),
         nir_iand(b, nir_inot(b, neg), nir_iand(b, emax, mzero)),
      };
      d = nir_imm_false(b);
      if (x->num_components > 1)
         d = nir_imm_zero(b, x->num_components, 1);
      for (unsigned i = 0; i < 10; i++)
         if (mask & (1u << i))
            d = nir_ior(b, d, cls[i]);
   } else if (starts(name, "llvm.fmuladd.") || starts(name, "llvm.fma."))
      /* no FMA on V3D (see air.fma below) */
      d = nir_fadd(b, nir_fmul(b, a[0], a[1]), a[2]);
   else if (starts(name, "llvm.fabs."))
      d = nir_fabs(b, a[0]);
   else if (starts(name, "llvm.copysign.")) {
      const uint64_t sign = 1ull << (a[0]->bit_size - 1);
      d = nir_ior(b, nir_iand_imm(b, a[0], (int64_t)(sign - 1)), nir_iand_imm(b, a[1], (int64_t)sign));
   } else if (starts(name, "llvm.minnum.") || starts(name, "llvm.minimum."))
      d = nir_fmin(b, a[0], a[1]);
   else if (starts(name, "llvm.maxnum.") || starts(name, "llvm.maximum."))
      d = nir_fmax(b, a[0], a[1]);
   else if (starts(name, "llvm.floor."))
      d = nir_ffloor(b, a[0]);
   else if (starts(name, "llvm.ceil."))
      d = nir_fceil(b, a[0]);
   else if (starts(name, "llvm.trunc."))
      d = nir_ftrunc(b, a[0]);
   else if (starts(name, "llvm.rint.") || starts(name, "llvm.roundeven."))
      d = nir_fround_even(b, a[0]);
   else if (starts(name, "llvm.sqrt."))
      d = nir_fsqrt(b, a[0]);
   else if (starts(name, "air.sin."))
      d = nir_fsin(b, a[0]);
   else if (starts(name, "air.cos."))
      d = nir_fcos(b, a[0]);
   else if (starts(name, "air.atan2."))
      d = nir_atan2(b, a[0], a[1]);
   else if (starts(name, "air.acos.") || starts(name, "air.asin.")) {
      /* acos(x) = atan2(sqrt(1 - x^2), x), asin(x) = atan2(x, sqrt(1 - x^2)) */
      nir_def *x = a[0];
      nir_def *r = nir_fsqrt(b, nir_fsub(b, nir_imm_floatN_t(b, 1.0, x->bit_size), nir_fmul(b, x, x)));
      d = starts(name, "air.acos.") ? nir_atan2(b, r, x) : nir_atan2(b, x, r);
   } else if (starts(name, "air.tan."))
      d = nir_fdiv(b, nir_fsin(b, a[0]), nir_fcos(b, a[0]));
   else if (starts(name, "air.tanh.") || starts(name, "air.sinh.") || starts(name, "air.cosh."))
      d = hyperbolic(b, a[0], name[4] == 't' ? 't' : name[4] == 's' ? 's' : 'c');
   else if (starts(name, "air.atanh."))
      d = nir_fmul_imm(b, nir_flog2(b, nir_fdiv(b, nir_fadd_imm(b, a[0], 1.0), nir_fsub_imm(b, 1.0, a[0]))), 0.5 * 0.6931471805599453);
   else if (starts(name, "air.sinpi.") || starts(name, "air.cospi.") || starts(name, "air.tanpi.")) {
      /* reduce to one period first, so that large arguments keep their fraction */
      nir_def *x = a[0]->bit_size == 16 ? nir_f2f32(b, a[0]) : a[0];
      x = nir_fmul_imm(b, nir_fsub(b, x, nir_fmul_imm(b, nir_fround_even(b, nir_fmul_imm(b, x, 0.5)), 2.0)), M_PI);
      d = name[4] == 's' ? nir_fsin(b, x) : name[4] == 'c' ? nir_fcos(b, x) : nir_fdiv(b, nir_fsin(b, x), nir_fcos(b, x));
      if (a[0]->bit_size == 16)
         d = nir_f2f16(b, d);
   } else if (starts(name, "air.is_uniform.")) {
      /* asks whether the compiler knows the value to be the same in the whole SIMD-group and only
       * picks between two equivalent ways to compute; "not known" is always a correct answer */
      d = nir_imm_zero(b, width, result_bits);
   } else if (starts(name, "llvm.usub.sat."))
      d = nir_isub(b, nir_umax(b, a[0], a[1]), a[1]);
   else if (starts(name, "llvm.uadd.sat."))
      d = nir_iadd(b, nir_umin(b, a[0], nir_inot(b, a[1])), a[1]);
   else if (starts(name, "air.atan."))
      d = nir_atan(b, a[0]);
   else if (starts(name, "air.step."))
      d = nir_sge(b, a[1], a[0]);
   else if (starts(name, "air.fast_fmax.") || starts(name, "air.fmax."))
      d = nir_fmax(b, a[0], a[1]);
   else if (starts(name, "air.fast_fmin.") || starts(name, "air.fmin."))
      d = nir_fmin(b, a[0], a[1]);
   else if (starts(name, "air.fmax3."))
      d = nir_fmax(b, nir_fmax(b, a[0], a[1]), a[2]);
   else if (starts(name, "air.fmin3."))
      d = nir_fmin(b, nir_fmin(b, a[0], a[1]), a[2]);
   else if (starts(name, "llvm.umax."))
      d = nir_umax(b, a[0], a[1]);
   else if (starts(name, "llvm.umin."))
      d = nir_umin(b, a[0], a[1]);
   else if (starts(name, "llvm.smax."))
      d = nir_imax(b, a[0], a[1]);
   else if (starts(name, "llvm.smin."))
      d = nir_imin(b, a[0], a[1]);
   else if (starts(name, "llvm.abs."))
      d = nir_iabs(b, a[0]);
   else if (starts(name, "air.dot."))
      d = nir_fdot(b, a[0], a[1]);
   else if (starts(name, "air.fast_saturate.") || starts(name, "air.saturate."))
      d = nir_fsat(b, a[0]);
   else if (starts(name, "air.fast_clamp.") || starts(name, "air.clamp."))
      d = nir_fmin(b, nir_fmax(b, a[0], a[1]), a[2]);
   else if (starts(name, "air.mix."))
      d = nir_flrp(b, a[0], a[1], a[2]);
   else if (starts(name, "air.fast_rsqrt."))
      d = nir_frsq(b, a[0]);
   else if (starts(name, "air.fast_fabs."))
      d = nir_fabs(b, a[0]);
   else if (starts(name, "air.fast_floor."))
      d = nir_ffloor(b, a[0]);
   else if (starts(name, "air.fast_fract."))
      d = nir_ffract(b, a[0]);
   else if (starts(name, "air.fast_pow."))
      d = nir_fpow(b, a[0], a[1]);
   else if (starts(name, "air.sign."))
      d = nir_fsign(b, a[0]);
   else if (starts(name, "air.dfdx."))
      d = deriv(b, a[0], false);
   else if (starts(name, "air.dfdy."))
      d = deriv(b, a[0], true);
   else if (starts(name, "air.fast_fma.") || starts(name, "air.fma."))
      /* V3D 7.1 has half multiply and add. Emit them separately as
       * the hardware has no fused multiply-add instruction. */
      d = nir_fadd(b, nir_fmul(b, a[0], a[1]), a[2]);
   else if (starts(name, "air.convert.f.f32.s.i32") || starts(name, "air.convert.f.v"))
      d = a[0]->bit_size == 1 ? nir_b2f32(b, a[0]) : nir_i2f32(b, a[0]);
   else if (starts(name, "air.convert.s.i32.f.f32"))
      d = nir_f2i32(b, a[0]);
   else if (starts(name, "air.any."))
      d = nir_bany(b, a[0]);
   else if (starts(name, "air.all."))
      d = nir_ball(b, a[0]);
   else if (!starts(name, "air.")) {
      return NULL;
   } else {
      /* air.<function>[.s|.u].<type> */
      char op[32];
      const char *type = strchr(name + 4, '.');
      if (type && type - name - 4 < (ptrdiff_t)sizeof(op)) {
         snprintf(op, sizeof(op), "%.*s", (int)(type - name - 4), name + 4);
         d = mf_air_math(b, op, a, nargs, starts(type, ".s."));
      }
   }
   return d;
}

/* emit_inst at 0ba904a with LLVM operands and type queries supplied by the
 * harness. Return the definition that set_def would have stored. */
static nir_def *
binary_instruction(nir_builder *b, LLVMOpcode op, nir_def *x, nir_def *y)
{
   switch (op) {
   case LLVMFAdd: return nir_fadd(b, x, y);
   case LLVMFSub: return nir_fsub(b, x, y);
   case LLVMFMul: return nir_fmul(b, x, y);
   case LLVMFDiv: return nir_fdiv(b, x, y);
   case LLVMAdd:  return nir_iadd(b, x, y);
   case LLVMSub:  return nir_isub(b, x, y);
   case LLVMMul:  return nir_imul(b, x, y);
   case LLVMAnd:  return nir_iand(b, x, y);
   case LLVMOr:   return nir_ior(b, x, y);
   case LLVMXor:  return nir_ixor(b, x, y);
   case LLVMShl:  return nir_ishl(b, x, shift_count(b, y));
   case LLVMLShr: return nir_ushr(b, x, shift_count(b, y));
   case LLVMAShr: return nir_ishr(b, x, shift_count(b, y));
   case LLVMUDiv: return nir_udiv(b, x, y);
   case LLVMSDiv: return nir_idiv(b, x, y);
   case LLVMURem: return nir_umod(b, x, y);
   case LLVMSRem: return nir_irem(b, x, y);
   case LLVMFRem: return nir_frem(b, x, y);
   default: return NULL;
   }
}

static nir_def *
unary_instruction(nir_builder *b, LLVMOpcode op, nir_def *s, unsigned bits)
{
   switch (op) {
   case LLVMFNeg: return nir_fneg(b, s);
   case LLVMSIToFP:
   case LLVMUIToFP:
   case LLVMFPToSI:
   case LLVMFPToUI: {
      const char k = op == LLVMSIToFP ? 's' : op == LLVMUIToFP ? 'u' : 'f';
      const char dk = op == LLVMFPToSI ? 's' : op == LLVMFPToUI ? 'u' : 'f';
      return convert(b, s, k, dk, bits);
   }
   case LLVMFPExt:
   case LLVMFPTrunc:
      return bits == 16 ? nir_f2f16(b, s) : nir_f2f32(b, s);
   case LLVMZExt:
   case LLVMSExt:
   case LLVMTrunc:
      if (s->bit_size == 1 && bits == 1)
         return s;
      if (s->bit_size == 1)
         return op == LLVMSExt ? nir_ineg(b, nir_b2iN(b, s, bits)) : nir_b2iN(b, s, bits);
      if (bits == 1)
         return nir_ine_imm(b, nir_iand_imm(b, s, 1), 0);
      return op == LLVMSExt ? nir_i2iN(b, s, bits) : nir_u2uN(b, s, bits);
   default: return NULL;
   }
}

static nir_def *
bitcast_instruction(nir_builder *b, nir_def *x, unsigned dn, unsigned dbits,
                    unsigned source_size, unsigned dest_size)
{
   if (x->num_components == dn && x->bit_size == dbits)
      return x;
   if (x->num_components * x->bit_size != dn * dbits || source_size != x->num_components * x->bit_size ||
       dest_size != dn * dbits)
      return NULL;
   return nir_bitcast_vector(b, x, dbits);
}

static nir_def *
element_instruction(nir_builder *b, nir_def *v, nir_def *s, nir_def *idx, unsigned lane)
{
   if (s)
      return idx ? nir_vector_insert(b, v, s, nir_u2u32(b, idx)) : nir_vector_insert_imm(b, v, s, lane);
   return idx ? nir_vector_extract(b, v, nir_u2u32(b, idx)) : nir_channel(b, v, lane);
}

static nir_def *
shuffle_instruction(nir_builder *b, nir_def *x, nir_def *y, const int32_t *mask, unsigned n, int32_t undef)
{
   nir_def *comps[16];
   for (unsigned i = 0; i < n && i < 16; i++) {
      int m = mask[i];
      if (m == undef)
         comps[i] = nir_undef(b, 1, x->bit_size);
      else if ((unsigned)m < x->num_components)
         comps[i] = nir_channel(b, x, m);
      else
         comps[i] = nir_channel(b, y, m - x->num_components);
   }
   return n == 1 ? comps[0] : nir_vec(b, comps, n);
}

/* Pointer branches of emit_inst and emit_cfg at f1935f6. Use the pointer
 * fields of aval directly, and return the diagnostic passed to fail(). */
static bool
is_mem_ptr(struct mf_air_pointer a)
{
   return a.kind == AV_PTR_UBO || a.kind == AV_PTR_SSBO || a.kind == AV_PTR_SHARED ||
          a.kind == AV_PTR_PRIV || a.kind == AV_PTR_GLOBAL;
}

static nir_def *
ptr_nn(nir_builder *b, struct mf_air_address a)
{
   if (a.root.kind == AV_NULL_PTR)
      return nir_imm_false(b);
   if (a.root.kind == AV_PTR_GLOBAL)
      return nir_ine_imm(b, a.offset, 0);
   return a.nn ? a.nn : nir_imm_true(b);
}

static nir_def *
ptr_which(nir_builder *b, struct mf_air_address a)
{
   return a.root.cand ? a.which : nir_imm_int(b, (int)a.root.res);
}

static uint64_t
ptr_cand(struct mf_air_pointer a)
{
   return a.cand ? a.cand : a.kind == AV_PTR_SSBO && a.res < 64u ? 1ull << a.res : 0;
}

static const char *
compare_pointer(nir_builder *b, LLVMIntPredicate pred, struct mf_air_address x,
                struct mf_air_address y, nir_def **out)
{
   struct mf_air_pointer a0 = x.root, a1 = y.root;
   if (a0.kind == AV_PTR_SSBO && a1.kind == AV_PTR_SSBO && (a0.cand || a1.cand)) {
      if (pred != LLVMIntEQ && pred != LLVMIntNE)
         return "comparison of pointers into one of several buffers";
      nir_def *nn0 = ptr_nn(b, x), *nn1 = ptr_nn(b, y);
      nir_def *same = nir_iand(b, nir_ieq(b, ptr_which(b, x), ptr_which(b, y)), nir_ieq(b, x.offset, y.offset));
      nir_def *eq = nir_bcsel(b, nir_iand(b, nn0, nn1), same, nir_inot(b, nir_ior(b, nn0, nn1)));
      *out = pred == LLVMIntEQ ? eq : nir_inot(b, eq);
   } else if ((is_mem_ptr(a0) && x.nn) || (is_mem_ptr(a1) && y.nn)) {
      if ((pred != LLVMIntEQ && pred != LLVMIntNE) || (!is_mem_ptr(a0) && a0.kind != AV_NULL_PTR) ||
          (!is_mem_ptr(a1) && a1.kind != AV_NULL_PTR))
         return "comparison of a pointer that may be null";
      nir_def *nn0 = ptr_nn(b, x), *nn1 = ptr_nn(b, y);
      nir_def *both_null = nir_inot(b, nir_ior(b, nn0, nn1));
      nir_def *eq = both_null;
      if (is_mem_ptr(a0) && is_mem_ptr(a1) && a0.kind == a1.kind && a0.res == a1.res && a0.priv == a1.priv)
         eq = nir_ior(b, both_null, nir_iand(b, nir_iand(b, nn0, nn1), nir_ieq(b, x.offset, y.offset)));
      *out = pred == LLVMIntEQ ? eq : nir_inot(b, eq);
   } else if (is_mem_ptr(a0) && is_mem_ptr(a1) && a0.kind == a1.kind && a0.res == a1.res &&
              a0.priv == a1.priv) {
      *out = icmp(b, pred, x.offset, y.offset);
   } else if ((a0.kind == AV_PTR_GLOBAL && a1.kind == AV_NULL_PTR) ||
              (a0.kind == AV_NULL_PTR && a1.kind == AV_PTR_GLOBAL)) {
      nir_def *set = ptr_nn(b, a0.kind == AV_PTR_GLOBAL ? x : y);
      if (pred != LLVMIntEQ && pred != LLVMIntNE)
         return "ordered comparison of a pointer with null";
      *out = pred == LLVMIntNE ? set : nir_inot(b, set);
   } else {
      bool n0 = a0.kind == AV_NULL_PTR || (a0.kind == AV_TEXTURE && a0.res == ~0u);
      bool n1 = a1.kind == AV_NULL_PTR || (a1.kind == AV_TEXTURE && a1.res == ~0u);
      bool eq = (n0 && n1) || (!n0 && !n1 && a0.kind == a1.kind && a0.res == a1.res);
      *out = nir_imm_bool(b, pred == LLVMIntEQ ? eq : !eq);
   }
   return NULL;
}

static bool
select_pointer(nir_builder *b, nir_def *cond, struct mf_air_address x, struct mf_air_address y,
               struct mf_air_address *out)
{
   const bool xn = x.root.kind == AV_NULL_PTR, yn = y.root.kind == AV_NULL_PTR;
   if (xn && yn) {
      *out = (struct mf_air_address){ .root = { AV_NULL_PTR, ~0u } };
      return true;
   }
   const uint64_t many = xn || yn || (!x.root.cand && !y.root.cand && x.root.res == y.root.res) ||
                         !ptr_cand(x.root) || !ptr_cand(y.root) ? 0 : ptr_cand(x.root) | ptr_cand(y.root);
   if ((!is_mem_ptr(x.root) && !xn) || (!is_mem_ptr(y.root) && !yn) || util_bitcount64(many) > 32 ||
       (!xn && !yn && !many && (x.root.kind != y.root.kind || x.root.res != y.root.res ||
                                x.root.priv != y.root.priv)))
      return false;
   struct mf_air_address k = xn ? y : x;
   out->root = k.root;
   out->root.cand = many ? many : k.root.cand;
   out->which = many ? nir_bcsel(b, cond, ptr_which(b, x), ptr_which(b, y)) : k.which;
   out->offset = nir_bcsel(b, cond, xn ? nir_imm_int(b, 0) : x.offset, yn ? nir_imm_int(b, 0) : y.offset);
   if (k.root.kind != AV_PTR_GLOBAL && (xn || yn || x.nn || y.nn))
      out->nn = nir_bcsel(b, cond, ptr_nn(b, x), ptr_nn(b, y));
   out->root.nn = out->nn != NULL;
   return true;
}

static const char *
store_pointer_phi(nir_builder *b, struct mf_air_pointer self, struct mf_air_address pa,
                  nir_variable *v, nir_variable *which, nir_variable *nn)
{
   if (pa.root.kind == AV_NULL_PTR) {
      nir_store_var(b, v, nir_imm_int(b, 0), 1);
      if (which)
         nir_store_var(b, which, nir_imm_int(b, self.res), 1);
      if (nn)
         nir_store_var(b, nn, nir_imm_false(b), 1);
      return NULL;
   }
   if (self.cand ? !ptr_cand(pa.root) || (ptr_cand(pa.root) & ~self.cand)
                 : !is_mem_ptr(pa.root) || pa.root.kind != self.kind || pa.root.res != self.res ||
                      pa.root.cand || pa.root.priv != self.priv)
      return "phi of pointers into different buffers";
   if (pa.nn && !nn)
      return "phi of a pointer that may be null, not seen as such";
   nir_store_var(b, v, pa.offset, 1);
   if (which)
      nir_store_var(b, which, ptr_which(b, pa), 1);
   if (nn)
      nir_store_var(b, nn, ptr_nn(b, pa), 1);
   return NULL;
}
