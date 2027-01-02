/* Lower complete memory texture instructions through C and Rust. Compare the
 * serialized shaders and render-stage mip masks before optimization. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "texel_reference.inc"
#include "texel_lower_reference.inc"

enum operation { READ_TEXEL, READ_SAMPLE, WRITE_TEXEL, WRITE_AT, SIZE_QUERY, LEVEL_QUERY };

struct shape {
   enum glsl_sampler_dim dimension;
   unsigned axes;
   bool array;
};

struct probe {
   enum operation op;
   struct shape shape;
   const struct fmt_desc *format;
   unsigned variant;
};

static void
texture_instruction(nir_builder *b, struct probe p, unsigned slot, nir_alu_type type, nir_def *lod)
{
   const bool read = p.op == READ_TEXEL || p.op == READ_SAMPLE;
   const bool ms = p.op == READ_SAMPLE;
   const bool levels = p.op == LEVEL_QUERY;
   const unsigned components = p.shape.axes + p.shape.array;
   const unsigned result = read ? 4 : levels ? 1 : components;
   nir_tex_instr *t = nir_tex_instr_create(b->shader, read + (!levels && lod));
   t->op = ms ? nir_texop_txf_ms : read ? nir_texop_txf : levels ? nir_texop_query_levels : nir_texop_txs;
   t->sampler_dim = ms ? GLSL_SAMPLER_DIM_MS : p.shape.dimension;
   t->is_array = p.shape.array;
   t->texture_index = slot;
   t->sampler_index = slot;
   t->dest_type = read ? type : nir_type_int32;
   if (read) {
      t->coord_components = components;
      t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, nir_undef(b, components, 32));
   }
   if (!levels && lod)
      t->src[read] = nir_tex_src_for_ssa(ms ? nir_tex_src_ms_index : nir_tex_src_lod, lod);
   nir_def_init(&t->instr, &t->def, result, 32);
   nir_builder_instr_insert(b, &t->instr);
   nir_mov(b, &t->def);
}

static struct blob
build(struct probe p, bool rust, uint32_t *mask)
{
   const uint32_t swizzles[] = {0, 0x05020304, 0x03030001, 0x01020100};
   const unsigned slot = 3;
   const unsigned variant = p.variant;
   const bool render = variant >= 2 && p.op != WRITE_TEXEL && p.op != WRITE_AT;
   nir_builder b = nir_builder_init_simple_shader(render ? MESA_SHADER_FRAGMENT : MESA_SHADER_COMPUTE,
                                                  mf_nir_options(&g_dev), "texel");
   uint8_t keys[MFCS_MAX_TEXTURES] = {0};
   uint32_t swizzle[MFCS_MAX_TEXTURES] = {0};
   keys[slot] = p.format ? p.format->key : 0;
   swizzle[slot] = swizzles[variant % ARRAY_SIZE(swizzles)];
   char error[256] = {0};
   struct lower_ctx lc = {
      .tex_fmt = keys, .tex_swz = swizzle, .ubo = render,
      .tex_mem_base = RP_UBO_FS_TEX, .tex_param_base = render ? MFCS_MAX_TEXTURES : 0,
      .mip_used = render && variant != 4 ? mask : NULL, .mip_slot_base = MFCS_MAX_TEXTURES,
      .err = error, .err_size = sizeof(error),
   };
   nir_def *lod = variant == 0 ? nir_imm_int(&b, 0) : variant == 2 ? nir_imm_int(&b, 3) : nir_undef(&b, 1, 32);
   const bool integer = p.format && fmt_is_int(p.format);
   const bool sign = integer && p.format->sgn;
   const nir_alu_type type = !integer ? nir_type_float32 : sign ? nir_type_int32 : nir_type_uint32;
   if (p.op == WRITE_AT) {
      /* The imageblock flush already has the SSBO index and byte address. */
      nir_def *index = nir_imm_int(&b, MFCS_TEX_SSBO_BASE + slot);
      nir_def *addr = nir_undef(&b, 1, 32);
      nir_def *value = nir_undef(&b, 4, 32);
      if (rust)
         pectin_texel_write_at(sample_builder(&b, &lc, p.format, slot), index, addr, value);
      else
         store_texel_at(&b, p.format, index, addr, value);
   } else {
      if (p.op == WRITE_TEXEL) {
         nir_def *coord = nir_undef(&b, 4, 32);
         nir_def *value = nir_undef(&b, 4, 32);
         nir_image_store(&b, nir_imm_int(&b, slot), coord, nir_imm_int(&b, 0), value, lod,
                         .image_dim = p.shape.dimension, .image_array = p.shape.array,
                         .format = !integer ? PIPE_FORMAT_R32G32B32A32_FLOAT
                                   : sign ? PIPE_FORMAT_R32G32B32A32_SINT : PIPE_FORMAT_R32G32B32A32_UINT,
                         .src_type = type);
      } else {
         texture_instruction(&b, p, slot, type, variant == 5 ? NULL : lod);
      }
      if (!nir_shader_instructions_pass(b.shader, rust ? lower_instr : reference_lower_instr, nir_metadata_none, &lc) ||
          lc.failed) {
         fprintf(stderr, "texel lowering failed op=%u variant=%u %s\n", p.op, variant, error);
         exit(1);
      }
   }
   nir_validate_shader(b.shader, "memory texture lowering");
   struct blob blob;
   blob_init(&blob);
   nir_serialize(&blob, b.shader, false);
   ralloc_free(b.shader);
   return blob;
}

static unsigned cases;
static size_t bytes;

static void
compare(struct probe p)
{
   uint32_t old_mask = 0, new_mask = 0;
   struct blob old = build(p, false, &old_mask);
   struct blob new = build(p, true, &new_mask);
   if (old.out_of_memory || new.out_of_memory || !old.size || old.size != new.size ||
       old_mask != new_mask || memcmp(old.data, new.data, old.size)) {
      fprintf(stderr, "texel mismatch op=%u format=%u dim=%u array=%d variant=%u bytes=%zu/%zu mips=%x/%x\n",
              p.op, p.format ? p.format->mtl : 0, p.shape.dimension, p.shape.array, p.variant, old.size, new.size,
              old_mask, new_mask);
      exit(1);
   }
   cases++;
   bytes += old.size;
   blob_finish(&old);
   blob_finish(&new);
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
      {GLSL_SAMPLER_DIM_CUBE, 2, false}, {GLSL_SAMPLER_DIM_CUBE, 2, true},
   };
   const struct shape flat = {GLSL_SAMPLER_DIM_2D, 2, false};
   for (unsigned v = 0; v < 6; v++) {
      compare((struct probe){LEVEL_QUERY, flat, NULL, v});
      for (unsigned i = 0; i < ARRAY_SIZE(shapes); i++)
         compare((struct probe){SIZE_QUERY, shapes[i], NULL, v});
   }
   unsigned formats = 0;
   for (unsigned key = 1; key <= UINT8_MAX; key++) {
      const struct fmt_desc *f = pectin_texture_slot(key);
      if (!f || fmt_is_tmu_only(f))
         continue;
      formats++;
      compare((struct probe){WRITE_AT, flat, f, 0});
      for (unsigned v = 0; v < 6; v++) {
         compare((struct probe){READ_SAMPLE, flat, f, v});
         for (unsigned i = 0; i < ARRAY_SIZE(shapes); i++) {
            /* AIR represents a cube face fetch as a 2D array fetch. */
            if (shapes[i].dimension != GLSL_SAMPLER_DIM_CUBE)
               compare((struct probe){READ_TEXEL, shapes[i], f, v});
            if (v < 4)
               compare((struct probe){WRITE_TEXEL, shapes[i], f, v});
         }
      }
   }
   mf_device_finish(&g_dev);
   printf("texel NIR matched %u shaders over %u formats (%zu bytes)\n", cases, formats, bytes);
   return formats == 0;
}
