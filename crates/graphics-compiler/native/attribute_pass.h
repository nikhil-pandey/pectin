/* Mesa output variables and builder operations for the Rust attribute passes.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. */
#ifndef PECTIN_ATTRIBUTE_PASS_H
#define PECTIN_ATTRIBUTE_PASS_H

struct rp_attribute_input {
   struct pectin_nir_alu alu;
   nir_def *value;
};

_Static_assert(sizeof(struct rp_attribute_input) == 24 && _Alignof(struct rp_attribute_input) == 8 &&
               offsetof(struct rp_attribute_input, alu) == 0 && offsetof(struct rp_attribute_input, value) == 16,
               "rp_attribute_input");
_Static_assert(VARYING_SLOT_POS == 0 && VARYING_SLOT_PSIZ == 12 && FRAG_RESULT_STENCIL == 1 &&
               FRAG_RESULT_SAMPLE_MASK == 3, "Mesa output locations");

static nir_variable *
rp_find_output(void *storage, bool fragment, int32_t location)
{
   struct rp_compile_job *job = storage;
   return nir_find_variable_with_location(fragment ? job->fs : job->vs, nir_var_shader_out, location);
}

static bool
rp_output_scalar(const nir_variable *out)
{
   return glsl_type_is_scalar(out->type);
}

static uint32_t
rp_output_components(const nir_variable *out)
{
   return glsl_get_vector_elements(out->type);
}

static uint32_t
rp_output_bits(const nir_variable *out)
{
   return glsl_get_bit_size(out->type);
}

static uint32_t
rp_begin_attribute(void *storage, bool fragment, nir_variable *out, struct rp_attribute_input *input)
{
   struct rp_compile_job *job = storage;
   nir_shader *shader = fragment ? job->fs : job->vs;
   job->attributes = nir_builder_at(nir_after_impl(nir_shader_get_entrypoint(shader)));
   nir_builder *b = &job->attributes;
   nir_def *value = nir_load_var(b, out);
   if (!value)
      abort();
   *input = (struct rp_attribute_input){ nir_alu_builder(b), value };
   return value->bit_size;
}

static nir_def *
rp_convert_attribute(void *storage, nir_def *value, uint32_t bits)
{
   struct rp_compile_job *job = storage;
   nir_builder *b = &job->attributes;
   return bits == 32 ? nir_f2f32(b, value) : nir_f2fN(b, value, bits);
}

static nir_def *
rp_store_point_size(void *storage, nir_variable *out, nir_def *size, nir_variable *position)
{
   struct rp_compile_job *job = storage;
   nir_builder *b = &job->attributes;
   nir_store_var(b, out, size, 0x1);
   return nir_load_var(b, position);
}

static void
rp_store_position(void *storage, nir_variable *out, nir_def *position)
{
   struct rp_compile_job *job = storage;
   nir_store_var(&job->attributes, out, position, 0xf);
   nir_progress(true, job->attributes.impl, nir_metadata_control_flow);
}

static void
rp_demote(void *storage, nir_def *discard)
{
   struct rp_compile_job *job = storage;
   nir_demote_if(&job->attributes, discard);
   job->fs->info.fs.uses_discard = true;
}

/* A mode change leaves the node attached until the final cleanup pass. */
static nir_variable *
rp_next_output(void *storage, nir_variable *previous, int32_t *location)
{
   struct rp_compile_job *job = storage;
   nir_variable *out = previous ? exec_node_data_next(nir_variable, previous, node)
                                : exec_node_data_head(nir_variable, &job->fs->variables, node);
   while (out && !(out->data.mode & nir_var_shader_out))
      out = exec_node_data_next(nir_variable, out, node);
   if (out)
      *location = out->data.location;
   return out;
}

static void
rp_temporary_output(void *storage, nir_variable *out, bool clear)
{
   struct rp_compile_job *job = storage;
   out->data.mode = nir_var_shader_temp;
   if (clear)
      job->fs->info.outputs_written &= ~BITFIELD64_BIT(out->data.location);
}

enum {
   RP_FS_PROGRESS, RP_FS_FIX_DEREFS, RP_FS_LOWER_GLOBALS, RP_FS_LOWER_VARS,
   RP_FS_REMOVE_DEAD_CODE, RP_FS_REMOVE_DEAD_OUTPUTS, RP_VS_LOWER_RETURNS,
};

static void
rp_attribute_pass(void *storage, uint8_t pass)
{
   struct rp_compile_job *job = storage;
   switch (pass) {
   case RP_FS_PROGRESS: nir_progress(true, nir_shader_get_entrypoint(job->fs), nir_metadata_control_flow); break;
   case RP_FS_FIX_DEREFS: nir_fixup_deref_modes(job->fs); break;
   case RP_FS_LOWER_GLOBALS: NIR_PASS(_, job->fs, nir_lower_global_vars_to_local); break;
   case RP_FS_LOWER_VARS: NIR_PASS(_, job->fs, nir_lower_vars_to_ssa); break;
   case RP_FS_REMOVE_DEAD_CODE: NIR_PASS(_, job->fs, nir_opt_dce); break;
   case RP_FS_REMOVE_DEAD_OUTPUTS: NIR_PASS(_, job->fs, nir_remove_dead_variables, nir_var_shader_out, NULL); break;
   case RP_VS_LOWER_RETURNS: NIR_PASS(_, job->vs, nir_lower_returns); break;
   default: abort();
   }
}

struct pectin_attribute_ops {
   nir_variable *(*find)(void *, bool, int32_t);
   bool (*scalar)(const nir_variable *);
   uint32_t (*components)(const nir_variable *);
   uint32_t (*bits)(const nir_variable *);
   uint32_t (*begin)(void *, bool, nir_variable *, struct rp_attribute_input *);
   nir_def *(*convert)(void *, nir_def *, uint32_t);
   nir_def *(*size)(void *, nir_variable *, nir_def *, nir_variable *);
   void (*position)(void *, nir_variable *, nir_def *);
   void (*demote)(void *, nir_def *);
   nir_variable *(*next)(void *, nir_variable *, int32_t *);
   void (*temporary)(void *, nir_variable *, bool);
   void (*pass)(void *, uint8_t);
};

_Static_assert(sizeof(struct pectin_attribute_ops) == 96 && _Alignof(struct pectin_attribute_ops) == 8 &&
               offsetof(struct pectin_attribute_ops, find) == 0 && offsetof(struct pectin_attribute_ops, scalar) == 8 &&
               offsetof(struct pectin_attribute_ops, components) == 16 && offsetof(struct pectin_attribute_ops, bits) == 24 &&
               offsetof(struct pectin_attribute_ops, begin) == 32 && offsetof(struct pectin_attribute_ops, convert) == 40 &&
               offsetof(struct pectin_attribute_ops, size) == 48 && offsetof(struct pectin_attribute_ops, position) == 56 &&
               offsetof(struct pectin_attribute_ops, demote) == 64 && offsetof(struct pectin_attribute_ops, next) == 72 &&
               offsetof(struct pectin_attribute_ops, temporary) == 80 && offsetof(struct pectin_attribute_ops, pass) == 88,
               "pectin_attribute_ops");

static const struct pectin_attribute_ops rp_attribute_ops = {
   .find = rp_find_output, .scalar = rp_output_scalar, .components = rp_output_components, .bits = rp_output_bits,
   .begin = rp_begin_attribute, .convert = rp_convert_attribute, .size = rp_store_point_size, .position = rp_store_position,
   .demote = rp_demote, .next = rp_next_output, .temporary = rp_temporary_output, .pass = rp_attribute_pass,
};

#endif
