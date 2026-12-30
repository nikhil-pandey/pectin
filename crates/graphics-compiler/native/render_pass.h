/* Project the Mesa builtins used by src/render_ffi/variants/instructions.rs.
 * An XR tile load has a component index. A color store has a live SSA source. */
#ifndef PECTIN_RENDER_PASS_H
#define PECTIN_RENDER_PASS_H

_Static_assert(nir_var_shader_in == 4 && nir_var_shader_out == 8 && VARYING_SLOT_PNTC == 25 &&
               FRAG_RESULT_DATA0 == 4 && GLSL_TYPE_FLOAT == 2, "Mesa render intrinsic fields");

struct rp_color_source {
   nir_def *rgba;
   uint32_t write_mask;
   uint8_t components, bits, base;
};

static const char *
rp_render_intrinsic(nir_instr *instr)
{
   return nir_intrinsic_infos[nir_instr_as_intrinsic(instr)->intrinsic].name;
}

static const nir_variable *
rp_render_variable(nir_instr *instr, uint32_t *mode)
{
   const nir_variable *var = nir_intrinsic_get_var(nir_instr_as_intrinsic(instr), 0);
   if (var)
      *mode = var->data.mode;
   return var;
}

static int32_t
rp_render_location(const nir_variable *var)
{
   return var->data.location;
}

static nir_def *
rp_point_input(nir_instr *instr, uint8_t *components)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   *components = in->def.num_components;
   return &in->def;
}

static bool
rp_tile_target(nir_instr *instr, uint64_t *target)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (!nir_src_is_const(in->src[0]))
      return false;
   *target = nir_src_as_uint(in->src[0]);
   return true;
}

static uint32_t
rp_tile_component(nir_instr *instr)
{
   return nir_intrinsic_component(nir_instr_as_intrinsic(instr));
}

static void
rp_color_source(nir_instr *instr, const nir_variable *var, struct rp_color_source *out)
{
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   nir_def *rgba = in->src[1].ssa;
   *out = (struct rp_color_source){
      .rgba = rgba, .write_mask = nir_intrinsic_write_mask(in), .components = rgba->num_components,
      .bits = rgba->bit_size, .base = glsl_get_base_type(var->type),
   };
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
rp_word_output(nir_builder *b, int32_t location)
{
   nir_variable *out = nir_variable_create(b->shader, nir_var_shader_out, glsl_uint_type(), "xr_word");
   if (out)
      out->data.location = location;
   return out;
}

static void
rp_store_word(nir_builder *b, nir_instr *instr, nir_variable *out, nir_def *word)
{
   nir_store_var(b, out, word, 1);
   nir_instr_remove(instr);
}

struct rp_render_ops {
   const char *(*intrinsic)(nir_instr *);
   const nir_variable *(*variable)(nir_instr *, uint32_t *);
   int32_t (*location)(const nir_variable *);
   nir_def *(*point)(nir_instr *, uint8_t *);
   bool (*target)(nir_instr *, uint64_t *);
   uint32_t (*component)(nir_instr *);
   void (*color)(nir_instr *, const nir_variable *, struct rp_color_source *);
   void (*before)(nir_builder *, nir_instr *);
   void (*after)(nir_builder *, nir_instr *);
   void (*replace)(nir_instr *, nir_def *);
   void (*rewrite_after)(nir_def *, nir_def *);
   void (*tile)(nir_instr *, nir_def *);
   nir_variable *(*output)(nir_builder *, int32_t);
   void (*store)(nir_builder *, nir_instr *, nir_variable *, nir_def *);
};
static const struct rp_render_ops rp_render_ops = {
   .intrinsic = rp_render_intrinsic, .variable = rp_render_variable, .location = rp_render_location,
   .point = rp_point_input,
   .target = rp_tile_target, .component = rp_tile_component, .color = rp_color_source,
   .before = pectin_nir_before, .after = rp_after, .replace = rp_replace_def,
   .rewrite_after = rp_rewrite_after, .tile = rp_rewrite_tile, .output = rp_word_output, .store = rp_store_word,
};

struct rp_render_source {
   const struct rp_render_ops *ops;
   uint32_t mask;
};

_Static_assert(sizeof(struct rp_render_ops) == 112 && _Alignof(struct rp_render_ops) == 8 &&
               offsetof(struct rp_render_ops, intrinsic) == 0 && offsetof(struct rp_render_ops, variable) == 8 &&
               offsetof(struct rp_render_ops, location) == 16 && offsetof(struct rp_render_ops, point) == 24 &&
               offsetof(struct rp_render_ops, target) == 32 && offsetof(struct rp_render_ops, component) == 40 &&
               offsetof(struct rp_render_ops, color) == 48 && offsetof(struct rp_render_ops, before) == 56 &&
               offsetof(struct rp_render_ops, after) == 64 && offsetof(struct rp_render_ops, replace) == 72 &&
               offsetof(struct rp_render_ops, rewrite_after) == 80 && offsetof(struct rp_render_ops, tile) == 88 &&
               offsetof(struct rp_render_ops, output) == 96 && offsetof(struct rp_render_ops, store) == 104,
               "rp_render_ops");
_Static_assert(sizeof(struct rp_render_source) == 16 && _Alignof(struct rp_render_source) == 8 &&
               offsetof(struct rp_render_source, ops) == 0 && offsetof(struct rp_render_source, mask) == 8,
               "rp_render_source");
_Static_assert(sizeof(struct rp_color_source) == 16 && _Alignof(struct rp_color_source) == 8 &&
               offsetof(struct rp_color_source, rgba) == 0 && offsetof(struct rp_color_source, write_mask) == 8 &&
               offsetof(struct rp_color_source, components) == 12 && offsetof(struct rp_color_source, bits) == 13 &&
               offsetof(struct rp_color_source, base) == 14, "rp_color_source");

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
