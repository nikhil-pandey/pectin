/* Read and replace one load on the fragment clone. Only the current
 * load supplies the UBO source, byte width, access flags and range. */
#ifndef PECTIN_FRAGMENT_PASS_H
#define PECTIN_FRAGMENT_PASS_H

static bool
rp_read_load(nir_instr *instr, struct pectin_fragment_load *load)
{
   return rp_fragment_load(nir_instr_as_intrinsic(instr), load);
}

static void
rp_replace_config(nir_builder *b, nir_instr *instr, const uint8_t (*bytes)[16][8])
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   nir_const_value values[NIR_MAX_VEC_COMPONENTS];
   memcpy(values, bytes, sizeof(values));
   b->cursor = nir_before_instr(instr);
   nir_def_replace(&in->def, nir_build_imm(b, in->def.num_components, in->def.bit_size, values));
}

static nir_def *
rp_load_lane(nir_builder *b, nir_instr *instr, uint32_t lane)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   unsigned bits = in->def.bit_size;
   return nir_load_ubo(b, 1, bits, in->src[0].ssa, nir_iadd_imm(b, in->src[1].ssa, lane * (bits / 8)),
                       .access = nir_intrinsic_access(in), .align_mul = bits / 8, .align_offset = 0,
                       .range_base = nir_intrinsic_range_base(in), .range = nir_intrinsic_range(in));
}

static nir_def *
rp_imm_float(nir_builder *b, double value, uint8_t bits)
{
   return nir_imm_floatN_t(b, value, bits);
}

static nir_def *
rp_imm_int(nir_builder *b, uint32_t value, uint8_t bits)
{
   return nir_imm_intN_t(b, value, bits);
}

static void
rp_replace_lanes(nir_builder *b, nir_instr *instr, nir_def **lanes)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   nir_def_replace(&in->def, nir_vec(b, lanes, in->def.num_components));
}

struct rp_load_ops {
   bool (*project)(nir_instr *, struct pectin_fragment_load *);
   void (*config)(nir_builder *, nir_instr *, const uint8_t (*)[16][8]);
   void (*before)(nir_builder *, nir_instr *);
   nir_def *(*load)(nir_builder *, nir_instr *, uint32_t);
   nir_def *(*floating)(nir_builder *, double, uint8_t);
   nir_def *(*integer)(nir_builder *, uint32_t, uint8_t);
   void (*replace)(nir_builder *, nir_instr *, nir_def **);
};
_Static_assert(sizeof(struct rp_load_ops) == 56 && _Alignof(struct rp_load_ops) == 8 &&
               offsetof(struct rp_load_ops, project) == 0 && offsetof(struct rp_load_ops, config) == 8 &&
               offsetof(struct rp_load_ops, before) == 16 && offsetof(struct rp_load_ops, load) == 24 &&
               offsetof(struct rp_load_ops, floating) == 32 && offsetof(struct rp_load_ops, integer) == 40 &&
               offsetof(struct rp_load_ops, replace) == 48, "rp_load_ops");

static void
rp_open_fragment(void *context, uint8_t kind, struct pectin_nir_pass *pass)
{
   static const struct rp_load_ops ops = {
      .project = rp_read_load, .config = rp_replace_config, .before = pectin_nir_before, .load = rp_load_lane,
      .floating = rp_imm_float, .integer = rp_imm_int, .replace = rp_replace_lanes,
   };
   struct rp_fragment *ctx = context;
   if (kind != PECTIN_NIR_CONFIG && kind != PECTIN_NIR_VALUES)
      abort();
   PECTIN_NIR_PASS(pass, &ctx->cursor, ctx->stage.tmpl, true, nir_metadata_control_flow, &ops);
}

#endif
