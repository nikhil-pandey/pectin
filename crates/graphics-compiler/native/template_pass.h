/* Stage objects and blob access for the Rust translation and fragment drivers.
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

struct rp_template_stage {
   struct rp_stage *stage;
   struct blob *packed;
};

struct rp_blob_view {
   const uint8_t *data;
   size_t size;
   bool failed;
};

_Static_assert(sizeof(struct blob) == 32 && _Alignof(struct blob) == 8, "opaque Mesa blob storage");
_Static_assert(sizeof(struct rp_template_stage) == 16 && _Alignof(struct rp_template_stage) == 8 &&
               offsetof(struct rp_template_stage, stage) == 0 && offsetof(struct rp_template_stage, packed) == 8,
               "rp_template_stage");
_Static_assert(sizeof(struct rp_blob_view) == 24 && _Alignof(struct rp_blob_view) == 8 &&
               offsetof(struct rp_blob_view, data) == 0 && offsetof(struct rp_blob_view, size) == 8 &&
               offsetof(struct rp_blob_view, failed) == 16, "rp_blob_view");

static struct rp_template_stage
rp_template_stage(struct mfrp_pipeline *p, bool fragment)
{
   struct rp_stage *stage = fragment ? &p->fs : &p->vs;
   return (struct rp_template_stage){stage, &stage->packed};
}

static struct rp_blob_view
rp_blob_view(const struct blob *blob)
{
   return (struct rp_blob_view){blob->data, blob->size, blob->out_of_memory};
}

static void
rp_serialize_stage(struct rp_stage *stage)
{
   stage->options = stage->tmpl->options;
   blob_init(&stage->packed);
   nir_serialize(&stage->packed, stage->tmpl, false);
}

static void
rp_release_stage(struct rp_stage *stage)
{
   ralloc_free(stage->tmpl);
   stage->tmpl = NULL;
}

static void
rp_copy_info(const struct mfrp_pipeline *p, struct rp_disk_pair *pair)
{
   /* The disk representation includes the initialized native padding. */
   memcpy(&pair->vs, &p->vs.info, sizeof(pair->vs));
   memcpy(&pair->fs, &p->fs.info, sizeof(pair->fs));
}

static void
rp_restore_info(struct rp_translate_context *ctx, const struct rp_disk_pair *pair)
{
   struct mfrp_pipeline *p = ctx->pipeline;
   p->vs.info = pair->vs;
   p->fs.info = pair->fs;
   ctx->vary.count = pair->header.varying_count;
   p->vs.options = p->fs.options = mf_nir_options(&g_dev);
}

static bool
rp_restore_stage(struct rp_stage *stage)
{
   stage->tmpl = rp_clone_template(stage);
   return stage->tmpl != NULL;
}

static void
rp_reset_stages(struct rp_translate_context *ctx)
{
   struct mfrp_pipeline *p = ctx->pipeline;
   ralloc_free(p->vs.tmpl);
   ralloc_free(p->fs.tmpl);
   memset(&p->vs.info, 0, sizeof(p->vs.info));
   memset(&p->fs.info, 0, sizeof(p->fs.info));
   p->vs.tmpl = p->fs.tmpl = NULL;
   ctx->vary.count = 0;
}

struct rp_template_storage {
   struct rp_template_stage (*select)(struct mfrp_pipeline *, bool);
   void (*serialize)(struct rp_stage *);
   void (*release)(struct rp_stage *);
   void (*copy_info)(const struct mfrp_pipeline *, struct rp_disk_pair *);
   void (*restore_info)(struct rp_translate_context *, const struct rp_disk_pair *);
   bool (*restore_stage)(struct rp_stage *);
   void (*reset)(struct rp_translate_context *);
   void (*init)(struct blob *);
   void (*finish)(struct blob *);
   bool (*write)(struct blob *, const void *, size_t);
   struct rp_blob_view (*view)(const struct blob *);
};

_Static_assert(sizeof(struct rp_template_storage) == 88 && _Alignof(struct rp_template_storage) == 8 &&
               offsetof(struct rp_template_storage, select) == 0 && offsetof(struct rp_template_storage, serialize) == 8 &&
               offsetof(struct rp_template_storage, release) == 16 && offsetof(struct rp_template_storage, copy_info) == 24 &&
               offsetof(struct rp_template_storage, restore_info) == 32 &&
               offsetof(struct rp_template_storage, restore_stage) == 40 &&
               offsetof(struct rp_template_storage, reset) == 48 && offsetof(struct rp_template_storage, init) == 56 &&
               offsetof(struct rp_template_storage, finish) == 64 && offsetof(struct rp_template_storage, write) == 72 &&
               offsetof(struct rp_template_storage, view) == 80, "rp_template_storage");

static const struct rp_template_storage rp_template_storage_ops = {
   .select = rp_template_stage, .serialize = rp_serialize_stage, .release = rp_release_stage,
   .copy_info = rp_copy_info, .restore_info = rp_restore_info, .restore_stage = rp_restore_stage,
   .reset = rp_reset_stages, .init = blob_init, .finish = blob_finish, .write = blob_write_bytes, .view = rp_blob_view,
};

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
   const struct rp_template_storage *storage;
   struct rp_vertex_position (*position)(struct mfrp_pipeline *);
   nir_variable *(*create_position)(struct mfrp_pipeline *, const char *);
   void (*write_position)(nir_function_impl *, nir_variable *, const float [4], uint32_t);
   struct rp_validation (*inputs)(const struct rp_translate_context *);
   bool (*float_input)(const struct mfrp_pipeline *, uint8_t);
   void (*append)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, uint8_t, uint8_t, uint8_t);
   struct rp_inspection (*inspect)(struct mfrp_pipeline *);
   void (*hash)(const struct mfrp_pipeline_desc *, uint8_t [32]);
   pectin_next_texture next_texture;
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
_Static_assert(sizeof(struct pectin_template_ops) == 168 && _Alignof(struct pectin_template_ops) == 8 &&
               offsetof(struct pectin_template_ops, begin) == 0 && offsetof(struct pectin_template_ops, lock) == 8 &&
               offsetof(struct pectin_template_ops, digest) == 16 && offsetof(struct pectin_template_ops, storage) == 24 &&
               offsetof(struct pectin_template_ops, position) == 32 && offsetof(struct pectin_template_ops, create_position) == 40 &&
               offsetof(struct pectin_template_ops, write_position) == 48 && offsetof(struct pectin_template_ops, inputs) == 56 &&
               offsetof(struct pectin_template_ops, float_input) == 64 &&
               offsetof(struct pectin_template_ops, append) == 72 &&
               offsetof(struct pectin_template_ops, inspect) == 80 && offsetof(struct pectin_template_ops, hash) == 88 &&
               offsetof(struct pectin_template_ops, next_texture) == 96 && offsetof(struct pectin_template_ops, publish) == 104 &&
               offsetof(struct pectin_template_ops, stage) == 112 && offsetof(struct pectin_template_ops, unlock) == 120 &&
               offsetof(struct pectin_template_ops, empty) == 128 && offsetof(struct pectin_template_ops, read_only) == 136 &&
               offsetof(struct pectin_template_ops, release) == 144 && offsetof(struct pectin_template_ops, now) == 152 &&
               offsetof(struct pectin_template_ops, log) == 160, "template operations");

#endif
