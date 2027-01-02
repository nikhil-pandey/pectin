/* Native pipeline creation and Mesa operations for the Rust translator.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. */
#ifndef PECTIN_TEMPLATE_PASS_H
#define PECTIN_TEMPLATE_PASS_H

/* The native pipeline owns its synchronization objects, shader stages and
 * the retained descriptor. The Rust creator supplies validated state. */
static struct pectin_fresh_pipeline
rp_allocate_pipeline(const struct mfrp_pipeline_desc *d, const struct pectin_samples *samples, const char *fragment)
{
   struct mfrp_pipeline *p = calloc(1, sizeof(*p));
   if (!p)
      return (struct pectin_fresh_pipeline){0};
   snprintf(p->name, sizeof(p->name), "%s+%s", d->vs_name, fragment);
   pthread_mutex_init(&p->lock, NULL);
   pthread_cond_init(&p->cond, NULL);
   p->samples = samples->count;
   p->ms.msaa = samples->msaa;
   p->topology_class = d->topology_class;
   p->ms.alpha_to_coverage = samples->coverage;
   p->ms.alpha_to_one = d->alpha_to_one != 0;
   p->ms.logic_op = d->logic_op;
   p->opengl = d->opengl;
   p->has_sample_mask = samples->mask;
   p->sample_mask = d->sample_mask;
   p->sample_coverage = d->sample_coverage;
   return (struct pectin_fresh_pipeline){p, &p->refs, &p->dname, &p->dconst};
}

static void
rp_set_pipeline_colors(struct mfrp_pipeline *p, const struct mfrp_pipeline_desc *d, const struct pectin_color_plan *plan)
{
   p->nrt = plan->count;
   p->ms.software_blend = plan->software;
   memcpy(p->color, plan->colors, sizeof(plan->colors));
   memcpy(p->rt_fmt, plan->formats, sizeof(plan->formats));
   memcpy(p->ms.blend, plan->blends, sizeof(plan->blends));
   memcpy(p->layout, d->layout, sizeof(p->layout));
}

static struct mfrp_pipeline_desc *
rp_allocate_descriptor(struct mfrp_pipeline *p)
{
   p->ddesc = malloc(sizeof(*p->ddesc));
   return p->ddesc;
}

static void
rp_count_translation(void)
{
   __atomic_fetch_add(&g_rp_ntranslations, 1, __ATOMIC_RELAXED);
}

static void
rp_creation_refused(const struct mfrp_pipeline *p, const char *error)
{
   logf_("mfrp: pipeline %s refused: %s", p->name, error);
}

struct rp_vertex_position {
   nir_function_impl *entry;
   nir_variable *variable;
};
_Static_assert(sizeof(struct rp_vertex_position) == 16 && _Alignof(struct rp_vertex_position) == 8 &&
               offsetof(struct rp_vertex_position, entry) == 0 && offsetof(struct rp_vertex_position, variable) == 8,
               "rp_vertex_position");

static struct rp_vertex_position
rp_vertex_position(struct mfrp_pipeline *p)
{
   nir_shader *vs = p->vs.tmpl;
   nir_function_impl *impl = nir_shader_get_entrypoint(vs);
   nir_variable *pos = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_POS);
   return (struct rp_vertex_position){impl, pos};
}

static nir_variable *
rp_create_position(struct mfrp_pipeline *p, const char *name)
{
   nir_shader *vs = p->vs.tmpl;
   nir_variable *pos = nir_variable_create(vs, nir_var_shader_out, glsl_vec4_type(), name);
   if (!pos)
      abort();
   pos->data.location = VARYING_SLOT_POS;
   vs->info.outputs_written |= VARYING_BIT_POS;
   return pos;
}

static void
rp_write_position(nir_function_impl *impl, nir_variable *pos, const float value[4], uint32_t mask)
{
   nir_builder b = nir_builder_at(nir_after_impl(impl));
   nir_store_var(&b, pos, nir_imm_vec4(&b, value[0], value[1], value[2], value[3]), mask);
   nir_progress(true, impl, nir_metadata_control_flow);
}

/* The translator owns both shader slots through validation and packing.
 * AIR and cache restoration can replace the pointers in those slots. */
struct rp_template_fields {
   uint64_t start;
   const char *name;
   nir_shader *const *vertex, *const *fragment;
   bool *vertex_only;
};
_Static_assert(sizeof(struct rp_template_fields) == 40 && _Alignof(struct rp_template_fields) == 8 &&
               offsetof(struct rp_template_fields, start) == 0 && offsetof(struct rp_template_fields, name) == 8 &&
               offsetof(struct rp_template_fields, vertex) == 16 && offsetof(struct rp_template_fields, fragment) == 24 &&
               offsetof(struct rp_template_fields, vertex_only) == 32, "translation fields");

static struct rp_template_fields
rp_template_fields(struct mfrp_pipeline *p)
{
   const uint64_t start = rp_now_us();
   p->cacheable = false;
   return (struct rp_template_fields){start, p->name, &p->vs.tmpl, &p->fs.tmpl, &p->vertex_only};
}

static void
rp_lock_frontend(void)
{
   pthread_mutex_lock(&g_front_lock);
}

static void
rp_unlock_frontend(void)
{
   pthread_mutex_unlock(&g_front_lock);
}

static void
rp_empty_fragment(struct mfrp_pipeline *p)
{
   p->fs.tmpl = rp_null_fs(&p->fs.info);
}

static void
rp_publish_read_only(struct mfrp_pipeline *p)
{
   /* WindowServer can query these two flags before translation is published.
    * Each is written once. Neither grants access to the rest of the stage. */
   __atomic_store_n(&p->vs.read_only, !p->vs.tmpl->info.writes_memory, __ATOMIC_RELAXED);
   __atomic_store_n(&p->fs.read_only, !p->fs.tmpl->info.writes_memory, __ATOMIC_RELAXED);
}

static void
rp_release_templates(struct mfrp_pipeline *p)
{
   ralloc_free(p->vs.tmpl);
   ralloc_free(p->fs.tmpl);
   p->vs.tmpl = p->fs.tmpl = NULL;
}

struct rp_validation;
struct rp_inspection;

/* The translation context, shaders and key stay live only for the duration
 * of the corresponding synchronous operations. No graph is published here. */
struct pectin_template_ops {
   struct rp_template_fields (*begin)(struct mfrp_pipeline *);
   void (*lock)(void);
   struct rp_air_cache (*digest)(const struct rp_translate_context *, const struct pectin_pipeline_key *);
   struct rp_vertex_position (*position)(struct mfrp_pipeline *);
   nir_variable *(*create_position)(struct mfrp_pipeline *, const char *);
   void (*write_position)(nir_function_impl *, nir_variable *, const float [4], uint32_t);
   struct rp_validation (*inputs)(const struct rp_translate_context *);
   bool (*float_input)(const struct mfrp_pipeline *, uint8_t);
   void (*append)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, uint8_t, uint8_t, uint8_t);
   struct rp_inspection (*inspect)(struct mfrp_pipeline *);
   void (*hash)(const struct mfrp_pipeline_desc *, uint8_t [32]);
   void (*publish)(const struct rp_translate_context *, const struct pectin_texture_usage *,
                   const struct pectin_texture_usage *, const struct pectin_texture_usage *);
   struct pectin_air_stage (*stage)(const struct rp_translate_context *, bool);
   void (*unlock)(void);
   void (*empty)(struct mfrp_pipeline *);
   void (*read_only)(struct mfrp_pipeline *);
   void (*release)(struct mfrp_pipeline *);
   uint64_t (*now)(void);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_template_ops) == 152 && _Alignof(struct pectin_template_ops) == 8 &&
               offsetof(struct pectin_template_ops, begin) == 0 && offsetof(struct pectin_template_ops, lock) == 8 &&
               offsetof(struct pectin_template_ops, digest) == 16 &&
               offsetof(struct pectin_template_ops, position) == 24 && offsetof(struct pectin_template_ops, create_position) == 32 &&
               offsetof(struct pectin_template_ops, write_position) == 40 && offsetof(struct pectin_template_ops, inputs) == 48 &&
               offsetof(struct pectin_template_ops, float_input) == 56 &&
               offsetof(struct pectin_template_ops, append) == 64 &&
               offsetof(struct pectin_template_ops, inspect) == 72 && offsetof(struct pectin_template_ops, hash) == 80 &&
               offsetof(struct pectin_template_ops, publish) == 88 &&
               offsetof(struct pectin_template_ops, stage) == 96 && offsetof(struct pectin_template_ops, unlock) == 104 &&
               offsetof(struct pectin_template_ops, empty) == 112 && offsetof(struct pectin_template_ops, read_only) == 120 &&
               offsetof(struct pectin_template_ops, release) == 128 && offsetof(struct pectin_template_ops, now) == 136 &&
               offsetof(struct pectin_template_ops, log) == 144, "template operations");

#endif
