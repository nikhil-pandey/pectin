/* Compare TMU selection, emitted instructions, and the cache masks derived
 * from the unmodified shader against the previous native implementation. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "tmu_reference.inc"

struct probe {
   nir_texop op;
   unsigned format, slot, sampler;
   unsigned components, capacity;
   enum glsl_sampler_dim dimension;
   nir_alu_type result;
   struct sampler_key key;
   bool compute, forbidden, unbound_zero, no_units;
   bool array, shadow, offset, minimum, base;
};

struct state {
   struct rp_unit units[MF_MAX_DRAW_TEXTURES];
   struct compute_fetches fetches;
   uint32_t count, wide, mips, textures, samplers;
   uint32_t tmu_textures, tmu_samplers, pairs[MFCS_MAX_TEXTURES];
   bool progress, failed;
   char error[256];
};

static void
insert_texture(nir_builder *b, struct probe p)
{
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 6);
   t->num_srcs = 0;
   t->op = p.op;
   t->texture_index = p.slot;
   t->sampler_index = p.sampler;
   t->sampler_dim = p.dimension;
   t->dest_type = p.result;
   t->is_array = p.array;
   t->is_shadow = p.shadow;
   t->coord_components = p.components;
   if (p.op != nir_texop_txs && p.op != nir_texop_query_levels)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_coord, nir_undef(b, p.components, 32));
   if (p.op == nir_texop_txl || p.op == nir_texop_txf || p.op == nir_texop_txs)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_lod, p.base ? nir_imm_int(b, 0) : nir_undef(b, 1, 32));
   if (p.op == nir_texop_txb)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_bias, nir_undef(b, 1, 32));
   if (p.op == nir_texop_txd) {
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_ddx, nir_undef(b, 2, 32));
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_ddy, nir_undef(b, 2, 32));
   }
   if (p.op == nir_texop_txf_ms)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_ms_index, nir_undef(b, 1, 32));
   if (p.offset)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_offset, nir_undef(b, 2, 32));
   if (p.minimum)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_min_lod, nir_undef(b, 1, 32));
   if (p.shadow)
      t->src[t->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_comparator, nir_undef(b, 1, 32));
   unsigned channels = p.op == nir_texop_lod || p.op == nir_texop_txs ? 2 :
                       p.op == nir_texop_query_levels || p.shadow ? 1 : 4;
   nir_def_init(&t->instr, &t->def, channels, 32);
   nir_builder_instr_insert(b, &t->instr);
   nir_mov(b, &t->def);
}

static struct blob
build(const struct probe *probes, unsigned count, bool rust, struct state *out)
{
   const struct probe p = probes[0];
   nir_builder b = nir_builder_init_simple_shader(p.compute ? MESA_SHADER_COMPUTE : MESA_SHADER_FRAGMENT,
                                                   mf_nir_options(&g_dev), "tmu");
   uint8_t formats[MFCS_MAX_TEXTURES] = {0};
   struct sampler_key keys[MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS] = {0};
   for (unsigned i = 0; i < count; i++) {
      const struct probe t = probes[i];
      if (t.slot < ARRAY_SIZE(formats) && t.format)
         formats[t.slot] = fmt_lookup(t.format)->key;
      if (t.sampler < ARRAY_SIZE(keys))
         keys[t.sampler] = t.key;
      insert_texture(&b, t);
   }
   memset(out, 0, sizeof(*out));
   out->textures = out->samplers = 1u << 31;
   (rust ? rp_scan_textures : reference_scan_textures)(b.shader, &out->textures, &out->samplers);
   (rust ? rp_scan_tmu : reference_scan_tmu)(b.shader, p.capacity, &out->tmu_textures, &out->tmu_samplers, out->pairs);
   struct lower_ctx lc = {
      .tex_fmt = formats, .smp = keys, .ubo = !p.compute, .unbound_zero = p.unbound_zero,
      .units = p.no_units ? NULL : out->units, .nunits = &out->count, .tex32 = &out->wide,
      .fetches = p.compute ? &out->fetches : NULL, .mip_used = p.compute ? NULL : &out->mips,
      .max_units = p.capacity, .tmu_forbidden_mask = p.forbidden ? UINT32_MAX : 0,
      .tex_mem_base = RP_UBO_FS_TEX, .tex_param_base = p.compute ? 0 : MFCS_MAX_TEXTURES,
      .err = out->error, .err_size = sizeof(out->error),
   };
   out->progress = nir_shader_instructions_pass(b.shader, rust ? lower_instr : reference_lower_instr,
                                               nir_metadata_none, &lc);
   out->failed = lc.failed;
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

static unsigned cases;
static size_t bytes;

static void
compare(const struct probe *probes, unsigned count)
{
   struct state before, after;
   struct blob old = build(probes, count, false, &before);
   struct blob new = build(probes, count, true, &after);
   if (memcmp(&before, &after, sizeof(before)) || old.out_of_memory || new.out_of_memory || !old.size ||
       old.size != new.size || memcmp(old.data, new.data, old.size)) {
      fprintf(stderr, "TMU mismatch case=%u op=%u format=%u count=%u bytes=%zu/%zu units=%u/%u error='%s'/'%s'\n",
              cases, probes[0].op, probes[0].format, count, old.size, new.size, before.count, after.count,
              before.error, after.error);
      exit(1);
   }
   cases++;
   bytes += old.size;
   blob_finish(&old);
   blob_finish(&new);
}

static void
rounding(struct probe p)
{
   const nir_texop ops[] = {nir_texop_tex, nir_texop_txl, nir_texop_txb, nir_texop_txd};
   const unsigned clamps[][2] = {
      {0, SMP_LOD_TOP}, {0, 0}, {128, 128}, {512, 512}, {385, 639}, {384, 640},
      {385, 640}, {385, 641}, {900, 256}, {SMP_LOD_TOP, SMP_LOD_TOP},
   };
   for (unsigned i = 0; i < ARRAY_SIZE(ops); i++) {
      p.op = ops[i];
      for (unsigned j = 0; j < ARRAY_SIZE(clamps); j++) {
         p.key.lod_min = clamps[j][0];
         p.key.lod_max_c = SMP_LOD_TOP - clamps[j][1];
         for (unsigned mode = 0; mode < 16; mode++) {
            p.compute = mode & 1;
            p.key.normalized = (mode >> 1) & 1;
            p.key.min_linear = (mode >> 2) & 1;
            p.key.mag_linear = (mode >> 3) & 1;
            p.components = 2 + j % 3;
            for (unsigned mip = 0; mip < 3; mip++) {
               p.key.mip = mip;
               compare(&p, 1);
            }
         }
      }
   }
}

static void
dispatch(struct probe base)
{
   const nir_texop ops[] = {nir_texop_tex, nir_texop_txl, nir_texop_txb, nir_texop_txd, nir_texop_txf,
                            nir_texop_txf_ms, nir_texop_txs, nir_texop_query_levels, nir_texop_lod,
                            nir_texop_tg4, nir_texop_texture_samples};
   for (unsigned i = 0; i < ARRAY_SIZE(ops); i++) {
      for (unsigned mode = 0; mode < 20; mode++) {
         struct probe p = base;
         p.op = ops[i];
         p.compute = i % 2;
         if (p.op == nir_texop_txf_ms) {
            /* Metal multisample reads always supply two coordinates. */
            if (mode >= 18)
               continue;
            p.dimension = GLSL_SAMPLER_DIM_MS;
         }
         switch (mode) {
         case 0: break;
         case 1: p.format = 0; break;
         case 2: p.format = 0; p.unbound_zero = true; break;
         case 3: p.slot = MFCS_MAX_TEXTURES; p.unbound_zero = true; break;
         case 4: p.key.used = 0; break;
         case 5: p.sampler = MF_AIR_INLINE_SAMPLER_BASE; break;
         case 6: p.sampler = MF_AIR_INLINE_SAMPLER_BASE + MF_AIR_MAX_INLINE_SAMPLERS; break;
         case 7: p.format = 115; p.key.min_linear = 1; break;
         case 8: p.format = 170; p.forbidden = true; break;
         case 9: p.format = 13; p.result = nir_type_uint32; break;
         case 10: p.format = 13; break;
         case 11: p.result = nir_type_float16; break;
         case 12: p.array = true; p.components = 3; break;
         case 13: p.shadow = true; p.format = 252; break;
         case 14: p.no_units = true; break;
         case 15: p.offset = true; break;
         case 16: p.minimum = true; break;
         case 17: p.base = true; break;
         case 18: p.dimension = GLSL_SAMPLER_DIM_1D; p.components = 1; break;
         case 19: p.dimension = GLSL_SAMPLER_DIM_3D; p.components = 3; break;
         }
         compare(&p, 1);
      }
   }
}

static void
combined_units(struct probe p)
{
   /* Include repeats at capacity, shared samplers, fetch-only units and a
    * shader that could exhaust even the largest combined unit table. */
   struct probe sequence[MF_MAX_DRAW_TEXTURES + 2];
   p.compute = true;
   for (unsigned i = 0; i < ARRAY_SIZE(sequence); i++) {
      sequence[i] = p;
      sequence[i].slot = i % MFCS_MAX_TEXTURES;
      sequence[i].sampler = i / MFCS_MAX_TEXTURES;
      sequence[i].format = i % 2 ? 115 : 70;
   }
   const unsigned capacities[] = {0, 1, MF_CS_MAX_TEXTURES, MF_MAX_DRAW_TEXTURES};
   for (unsigned i = 0; i < ARRAY_SIZE(capacities); i++) {
      sequence[0].capacity = capacities[i];
      for (unsigned n = 1; n <= ARRAY_SIZE(sequence); n++)
         compare(sequence, n);
   }
   sequence[0].capacity = 2;
   sequence[2] = sequence[0];
   sequence[3] = sequence[1];
   sequence[3].op = nir_texop_txf;
   sequence[3].base = true;
   compare(sequence, 4);
   sequence[0].capacity = 3;
   sequence[4] = sequence[3];
   sequence[4].base = false;
   compare(sequence, 5);
   sequence[5].offset = true;
   compare(sequence, 6);
}

static void
access_decisions(void)
{
   struct mfcs_bindings bind = {0};
   const unsigned slot = MFCS_MAX_TEXTURES - 1;
   struct mfcs_texture *src = &bind.textures[slot];
   bind.buffers[MFCS_MAX_BUFFERS - 1].handle = bind.textures[0].handle = 7;
   const uint32_t local[] = {16, 16, 1};
   const uint32_t grids[][3] = {
      {0, 1, 1}, {1, 0, 1}, {16, 16, 1}, {17, 16, 1}, {256, 256, 1},
      {257, 256, 1}, {1, 1, 2}, {UINT32_MAX, UINT32_MAX, 1},
   };
   for (unsigned levels = 0; levels <= MFCS_MAX_LEVELS + 1; levels++) {
      for (unsigned i = 0; i < 256; i++) {
         *src = (struct mfcs_texture){
            .width = i & 1 ? 1024 : 1023, .height = 1024,
            .handle = i & 2 ? 7 : 0, .kind = i & 4 ? MFCS_TEX_CUBE : MFCS_TEX_2D,
            .layers = i & 8 ? 2 : 1, .levels = levels,
         };
         struct compute_fetches uses = {.base = i & 16 ? 1u << slot : 0, .other = i & 32 ? 1u << slot : 0};
         uint32_t textures = (1u << slot) | (i & 64 ? 1 : 0);
         uint32_t buffers = i & 128 ? 1u << (MFCS_MAX_BUFFERS - 1) : 0;
         if (base_copy_only(uses, slot, &bind, textures, buffers) !=
             reference_base_copy_only(uses, slot, &bind, textures, buffers))
            abort();
         for (unsigned g = 0; g < ARRAY_SIZE(grids); g++) {
            const uint32_t *grid = grids[g];
            if (prefer_raster_reads(src, grid, local, NULL) != reference_prefer_raster_reads(src, grid, local, NULL) ||
                prefer_raster_reads(src, grid, local, grid) != reference_prefer_raster_reads(src, grid, local, grid))
               abort();
         }
      }
   }
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const struct probe p = {
      .op = nir_texop_tex, .format = 70, .slot = 3, .sampler = 2, .components = 2,
      .dimension = GLSL_SAMPLER_DIM_2D, .result = nir_type_float32, .capacity = MF_MAX_DRAW_TEXTURES,
      .key = {.used = 1, .normalized = 1},
   };
   /* Linear filtering must reject input wider than the four-lane builder. */
   struct probe wide = p;
   wide.components = 5;
   wide.key.min_linear = wide.key.mag_linear = true;
   for (unsigned rust = 0; rust <= 1; ++rust) {
      struct state result;
      struct blob graph = build(&wide, 1, rust, &result);
      blob_finish(&graph);
      if (!result.failed || strcmp(result.error, "unsupported texture vector shape")) {
         fprintf(stderr, "wide coordinate was not rejected by %s\n", rust ? "Rust" : "C");
         return 1;
      }
   }
   rounding(p);
   dispatch(p);
   combined_units(p);
   access_decisions();
   mf_device_finish(&g_dev);
   printf("TMU NIR and binding state matched %u shaders (%zu bytes)\n", cases, bytes);
   return 0;
}
