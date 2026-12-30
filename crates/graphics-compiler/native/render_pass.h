/* Project the Mesa builtins used by src/render_ffi/variants/instructions.rs.
 * An XR tile load has a component index. A color store has a live SSA source. */
#ifndef PECTIN_RENDER_PASS_H
#define PECTIN_RENDER_PASS_H

struct rp_color_source {
   nir_def *rgba;
   uint32_t component, write_mask;
   uint8_t components, bits;
   bool floating;
};

static bool
rp_color_source(nir_instr *instr, struct rp_color_source *out)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic == nir_intrinsic_load_tlb_color_brcm) {
      if (!nir_src_is_const(in->src[0]) || nir_src_as_uint(in->src[0]) != 0)
         return false;
      *out = (struct rp_color_source){ .component = nir_intrinsic_component(in) };
      return true;
   }
   if (in->intrinsic != nir_intrinsic_store_deref)
      return false;
   nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_out || var->data.location != FRAG_RESULT_DATA0)
      return false;
   nir_def *rgba = in->src[1].ssa;
   *out = (struct rp_color_source){
      .rgba = rgba, .write_mask = nir_intrinsic_write_mask(in), .components = rgba->num_components,
      .bits = rgba->bit_size, .floating = glsl_get_base_type(var->type) == GLSL_TYPE_FLOAT,
   };
   return true;
}

static bool
rp_base_load(nir_instr *instr)
{
   return nir_instr_as_intrinsic(instr)->intrinsic == nir_intrinsic_load_base_vertex;
}

static nir_def *
rp_point_input(nir_instr *instr, uint8_t *components)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic != nir_intrinsic_load_deref)
      return NULL;
   const nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_in || var->data.location != VARYING_SLOT_PNTC)
      return NULL;
   *components = in->def.num_components;
   return &in->def;
}

static void rp_after(nir_builder *b, nir_instr *instr) { b->cursor = nir_after_instr(instr); }
static void rp_replace_def(nir_instr *instr, nir_def *v) { nir_def_replace(&nir_instr_as_intrinsic(instr)->def, v); }
static void rp_rewrite_after(nir_def *old, nir_def *v) { nir_def_rewrite_uses_after(old, v); }

static void
rp_rewrite_tile(nir_instr *instr, nir_def *value)
{
   nir_def_rewrite_uses(&nir_instr_as_intrinsic(instr)->def, value);
   nir_instr_remove(instr);
}

static nir_variable *
rp_word_output(nir_builder *b)
{
   nir_variable *out = nir_variable_create(b->shader, nir_var_shader_out, glsl_uint_type(), "xr_word");
   if (out)
      out->data.location = FRAG_RESULT_DATA0;
   return out;
}

static void
rp_store_word(nir_builder *b, nir_instr *instr, nir_variable *out, nir_def *word)
{
   nir_store_var(b, out, word, 1);
   nir_instr_remove(instr);
}

struct rp_render_ops {
   bool (*base)(nir_instr *);
   nir_def *(*point)(nir_instr *, uint8_t *);
   bool (*color)(nir_instr *, struct rp_color_source *);
   void (*before)(nir_builder *, nir_instr *);
   void (*after)(nir_builder *, nir_instr *);
   void (*replace)(nir_instr *, nir_def *);
   void (*rewrite_after)(nir_def *, nir_def *);
   void (*tile)(nir_instr *, nir_def *);
   nir_variable *(*output)(nir_builder *);
   void (*store)(nir_builder *, nir_instr *, nir_variable *, nir_def *);
};
static const struct rp_render_ops rp_render_ops = {
   .base = rp_base_load, .point = rp_point_input, .color = rp_color_source,
   .before = pectin_nir_before, .after = rp_after, .replace = rp_replace_def,
   .rewrite_after = rp_rewrite_after, .tile = rp_rewrite_tile, .output = rp_word_output, .store = rp_store_word,
};

struct rp_render_source {
   const struct rp_render_ops *ops;
   uint32_t mask;
};

_Static_assert(sizeof(struct rp_render_ops) == 80 && _Alignof(struct rp_render_ops) == 8 &&
               offsetof(struct rp_render_ops, base) == 0 && offsetof(struct rp_render_ops, point) == 8 &&
               offsetof(struct rp_render_ops, color) == 16 && offsetof(struct rp_render_ops, before) == 24 &&
               offsetof(struct rp_render_ops, after) == 32 && offsetof(struct rp_render_ops, replace) == 40 &&
               offsetof(struct rp_render_ops, rewrite_after) == 48 && offsetof(struct rp_render_ops, tile) == 56 &&
               offsetof(struct rp_render_ops, output) == 64 && offsetof(struct rp_render_ops, store) == 72,
               "rp_render_ops");
_Static_assert(sizeof(struct rp_render_source) == 16 && _Alignof(struct rp_render_source) == 8 &&
               offsetof(struct rp_render_source, ops) == 0 && offsetof(struct rp_render_source, mask) == 8,
               "rp_render_source");
_Static_assert(sizeof(struct rp_color_source) == 24 && _Alignof(struct rp_color_source) == 8 &&
               offsetof(struct rp_color_source, rgba) == 0 && offsetof(struct rp_color_source, component) == 8 &&
               offsetof(struct rp_color_source, write_mask) == 12 && offsetof(struct rp_color_source, components) == 16 &&
               offsetof(struct rp_color_source, bits) == 17 && offsetof(struct rp_color_source, floating) == 18,
               "rp_color_source");

#ifdef PECTIN_COMPILER_COMPARISON
_Static_assert(sizeof(struct rp_xr_lower) == 16 && _Alignof(struct rp_xr_lower) == 8 &&
               offsetof(struct rp_xr_lower, packed) == 0 && offsetof(struct rp_xr_lower, mask) == 8 &&
               offsetof(struct rp_xr_lower, invalid) == 12, "rp_xr_lower");

bool pectin_test_render_intrinsic(const struct rp_render_ops *, struct pectin_nir_alu, nir_instr *,
                                  uint8_t, struct rp_xr_lower *);

static bool
rp_lower_base_vertex(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   return pectin_test_render_intrinsic(&rp_render_ops, nir_alu_builder(b), &in->instr, PECTIN_NIR_BASE, NULL);
}

static bool
rp_flip_point_coord(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   return pectin_test_render_intrinsic(&rp_render_ops, nir_alu_builder(b), &in->instr, PECTIN_NIR_POINT, NULL);
}

static bool
rp_xr_instr(nir_builder *b, nir_intrinsic_instr *in, void *arg)
{
   return pectin_test_render_intrinsic(&rp_render_ops, nir_alu_builder(b), &in->instr, PECTIN_NIR_XR, arg);
}
#endif
#endif
