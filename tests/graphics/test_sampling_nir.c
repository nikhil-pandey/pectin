/* Compare raw-memory samples, gathers and LOD queries before NIR optimization. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "texel_reference.inc"
#include "sampling_reference.inc"

struct shape {
   enum glsl_sampler_dim dimension;
   unsigned axes;
   bool array;
};

struct probe {
   struct shape shape;
   nir_texop op;
   unsigned variant;
};

static struct blob
build(struct probe p, bool rust, uint32_t *mip_used)
{
   const unsigned i = p.variant;
   const bool fragment = i % 4 < 2;
   const bool shadow = i >= 16 && p.op != nir_texop_lod;
   const unsigned formats[] = {70, 115, 10, 53, 240, 130, 13, 80};
   const struct fmt_desc *format = p.op == nir_texop_lod ? NULL : fmt_lookup(shadow ? 252 : formats[i % 8]);
   if (p.op != nir_texop_lod && (!format || fmt_is_tmu_only(format)))
      abort();
   nir_builder b = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_COMPUTE,
                                                   mf_nir_options(&g_dev), "sample");
   /* The instruction describes the inputs to both builders. Keep it detached
    * so only the emitted shader is serialized and validated. */
   nir_tex_instr *tex = nir_tex_instr_create(b.shader, 6);
   tex->num_srcs = 0;
   tex->op = p.op;
   tex->sampler_dim = p.shape.dimension;
   tex->is_array = p.shape.array;
   tex->is_shadow = shadow;
   tex->coord_components = p.shape.axes + (p.shape.array && p.op != nir_texop_lod);
   tex->component = i % 4;
   nir_def *coord = nir_undef(&b, tex->coord_components, 32);
   tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_coord, coord);
   if (shadow)
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_comparator, nir_undef(&b, 1, 32));
   if (p.op == nir_texop_txl)
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_lod, nir_undef(&b, 1, 32));
   if (p.op == nir_texop_txb)
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_bias, nir_undef(&b, 1, 32));
   if (p.op == nir_texop_txd) {
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_ddx, nir_undef(&b, p.shape.axes, 32));
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_ddy, nir_undef(&b, p.shape.axes, 32));
   }
   if (p.op != nir_texop_lod && p.shape.dimension != GLSL_SAMPLER_DIM_CUBE && i % 2)
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_offset, nir_undef(&b, p.shape.axes, 32));
   if (p.op != nir_texop_lod && p.op != nir_texop_tg4 && i % 5 == 1)
      tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(nir_tex_src_min_lod, nir_undef(&b, 1, 32));

   const struct sampler_key key = {
      .used = 1, .normalized = (i / 3) % 2,
      .min_linear = (i / 2) % 2, .mag_linear = (i / 4) % 2, .mip = (i / 2) % 3,
      .addr_s = i % 6, .addr_t = (i + 1) % 6, .addr_r = (i + 3) % 6, .border = (i / 6) % 3,
      .compare = i % 8, .lod_min = (i % 5) * 128, .lod_max_c = i % 2 ? 321 : 0,
   };
   const struct lower_ctx lc = {
      .ubo = fragment, .tex_mem_base = RP_UBO_FS_TEX, .tex_param_base = fragment ? MFCS_MAX_TEXTURES : 0,
      .mip_used = fragment ? mip_used : NULL, .mip_slot_base = 2,
   };
   nir_def *result = rust ? lower_sample(sample_builder(&b, &lc, format, 3), tex, &key, coord)
                          : reference_sample(&b, &lc, tex, format, 3, &key, coord);
   nir_mov(&b, result);
   nir_validate_shader(b.shader, "raw texture sample");
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

static size_t
compare(struct probe p)
{
   uint32_t old_mask = 0, new_mask = 0;
   struct blob old = build(p, false, &old_mask);
   struct blob new = build(p, true, &new_mask);
   if (old.out_of_memory || new.out_of_memory || !old.size || old.size != new.size ||
       old_mask != new_mask || memcmp(old.data, new.data, old.size)) {
      fprintf(stderr, "sampling mismatch dim=%u array=%d op=%u variant=%u bytes=%zu/%zu mips=%x/%x\n",
              p.shape.dimension, p.shape.array, p.op, p.variant, old.size, new.size, old_mask, new_mask);
      exit(1);
   }
   size_t bytes = old.size;
   blob_finish(&old);
   blob_finish(&new);
   return bytes;
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const struct shape shapes[] = {
      {GLSL_SAMPLER_DIM_1D, 1, false}, {GLSL_SAMPLER_DIM_1D, 1, true},
      {GLSL_SAMPLER_DIM_2D, 2, false}, {GLSL_SAMPLER_DIM_2D, 2, true},
      {GLSL_SAMPLER_DIM_3D, 3, false},
      {GLSL_SAMPLER_DIM_CUBE, 3, false}, {GLSL_SAMPLER_DIM_CUBE, 3, true},
   };
   const nir_texop ops[] = {nir_texop_tex, nir_texop_txb, nir_texop_txl, nir_texop_txd, nir_texop_tg4, nir_texop_lod};
   unsigned count = 0;
   size_t bytes = 0;
   for (unsigned s = 0; s < ARRAY_SIZE(shapes); s++) {
      for (unsigned op = 0; op < ARRAY_SIZE(ops); op++) {
         if (ops[op] == nir_texop_tg4 && shapes[s].dimension != GLSL_SAMPLER_DIM_2D &&
             shapes[s].dimension != GLSL_SAMPLER_DIM_CUBE)
            continue;
         for (unsigned v = 0; v < 24; v++) {
            bytes += compare((struct probe){shapes[s], ops[op], v});
            count++;
         }
      }
   }
   mf_device_finish(&g_dev);
   printf("sampling NIR matched %u shaders (%zu bytes)\n", count, bytes);
   return 0;
}
