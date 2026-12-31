/* Mesa resource access for the read-only template scan. Adapted from
 * graphics/compiler/mfcs.c at 9dd5442. The Rust classifier selects the
 * index source before this cursor advances to another instruction. */
#ifndef PECTIN_RESOURCE_PASS_H
#define PECTIN_RESOURCE_PASS_H

struct cs_access {
   const char *name;
   const unsigned *sampler;
   uint32_t index, texture_op;
   const nir_intrinsic_instr *intrinsic;
};

struct pectin_cs_analysis {
   const struct wg_operations *workgroup;
   struct cs_scan_source (*template_source)(void *);
   struct cs_scan_source (*divergence_source)(void *);
   struct wg_context *(*function)(struct cs_scan *, bool);
   bool (*access)(struct cs_scan *, struct cs_access *);
   void (*release)(void *);
   bool (*index)(const nir_intrinsic_instr *, uint32_t, uint32_t *);
};

_Static_assert(sizeof(struct cs_scan_source) == 32 && _Alignof(struct cs_scan_source) == 8 &&
               offsetof(struct cs_scan_source, cursor) == 0 && offsetof(struct cs_scan_source, shader) == 8 &&
               offsetof(struct cs_scan_source, usage) == 16 && offsetof(struct cs_scan_source, shared) == 24 &&
               offsetof(struct cs_scan_source, buffers) == 28, "cs_scan_source");
_Static_assert(sizeof(struct cs_access) == 32 && _Alignof(struct cs_access) == 8 &&
               offsetof(struct cs_access, name) == 0 && offsetof(struct cs_access, sampler) == 8 &&
               offsetof(struct cs_access, index) == 16 && offsetof(struct cs_access, texture_op) == 20 &&
               offsetof(struct cs_access, intrinsic) == 24, "cs_access");
_Static_assert(sizeof(struct pectin_cs_analysis) == 56 && _Alignof(struct pectin_cs_analysis) == 8 &&
               offsetof(struct pectin_cs_analysis, workgroup) == 0 && offsetof(struct pectin_cs_analysis, template_source) == 8 &&
               offsetof(struct pectin_cs_analysis, divergence_source) == 16 && offsetof(struct pectin_cs_analysis, function) == 24 &&
               offsetof(struct pectin_cs_analysis, access) == 32 && offsetof(struct pectin_cs_analysis, release) == 40 &&
               offsetof(struct pectin_cs_analysis, index) == 48,
               "pectin_cs_analysis");

static const struct pectin_cs_analysis cs_analysis;

static struct wg_context *
cs_next_function(struct cs_scan *scan, bool divergence)
{
   nir_function_impl *impl = scan_next_function(&scan->walk);
   if (!impl)
      return NULL;
   scan->workgroup = (struct wg_context){ .impl = impl, .scan = divergence ? WG_DIVERGENCE : WG_BARRIERS };
   return &scan->workgroup;
}

/* Keep Mesa cursor and source access here. Rust reads the sampler only
 * for a sampling operation, before asking the cursor for the next operand. */
static bool
cs_next_access(struct cs_scan *scan, struct cs_access *out)
{
   _Static_assert(nir_texop_txf == 4 && nir_texop_txf_ms == 5 &&
                  nir_texop_txs == 8 && nir_texop_query_levels == 11, "Mesa texture operations");
   nir_instr *instr;
   while ((instr = scan_next_instruction(&scan->walk))) {
      if (instr->type == nir_instr_type_tex) {
         const nir_tex_instr *t = nir_instr_as_tex(instr);
         *out = (struct cs_access){ .texture_op = t->op, .index = t->texture_index,
                                   .sampler = &t->sampler_index };
         return true;
      }
      if (instr->type != nir_instr_type_intrinsic)
         continue;
      const nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
      *out = (struct cs_access){ .name = nir_intrinsic_infos[in->intrinsic].name, .intrinsic = in };
      return true;
   }
   return false;
}

static bool
cs_access_index(const nir_intrinsic_instr *in, uint32_t source, uint32_t *index)
{
   if (source >= nir_intrinsic_infos[in->intrinsic].num_srcs || !nir_src_is_const(in->src[source]))
      return false;
   *index = (uint32_t)nir_src_as_uint(in->src[source]);
   return true;
}

#endif
