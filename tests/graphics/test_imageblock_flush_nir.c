/* Compare complete compute imageblock lowering including cleanup and errors. */
#define PECTIN_COMPILER_COMPARISON 1
#include "../../crates/graphics-compiler/native/compiler_abi.c"
#include "mfv3d_offline.h"
#include "imageblock_flush_reference.inc"

enum source {
   CONSTANTS, OFFSETS, DYNAMIC_WIDTH, DYNAMIC_HEIGHT, DYNAMIC_ALL,
};

struct region {
   unsigned width, height, stride, physical;
   bool coherent;
   enum source source;
};

static nir_shader *
make_shader(struct region region, enum pipe_format format, unsigned count, unsigned bad_slot)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(&g_dev), "imageblock");
   b.shader->info.shared_size = 4096;
   b.shader->info.workgroup_size[0] = region.physical;
   b.shader->info.workgroup_size[1] = b.shader->info.workgroup_size[2] = 1;
   nir_def *wg = nir_load_workgroup_id(&b);
   nir_def *x = nir_channel(&b, wg, 0);
   nir_def *y = nir_channel(&b, wg, 1);
   const bool dynamic = region.source == DYNAMIC_ALL;
   const bool offsets = region.source == OFFSETS;
   nir_def *w = dynamic || region.source == DYNAMIC_WIDTH ? x : nir_imm_int(&b, region.width);
   nir_def *h = dynamic || region.source == DYNAMIC_HEIGHT ? y : nir_imm_int(&b, region.height);
   nir_def *dst = nir_vec4(&b, x, y, w, h);
   nir_def *origin = dynamic ? nir_vec4(&b, y, x, x, y) : nir_imm_ivec4(&b, offsets, offsets * 2, 0, 0);
   nir_def *member = dynamic ? x : nir_imm_int(&b, offsets * 4);
   nir_def *lod = dynamic ? y : nir_imm_int(&b, offsets);
   for (unsigned i = 0; i < count; ++i) {
      const unsigned slot = i == count / 2 ? bad_slot : 3;
      const enum pipe_format slice = i == count / 2 ? format : PIPE_FORMAT_R16G16_FLOAT;
      nir_image_store(&b, nir_imm_int(&b, slot), dst, member, origin, lod,
                      .image_dim = GLSL_SAMPLER_DIM_SUBPASS, .format = slice,
                      .src_type = nir_type_uint32, .access = region.coherent ? ACCESS_COHERENT : 0);
   }
   return b.shader;
}

static unsigned cases;
static size_t bytes;

static void
compare(struct region region, enum pipe_format slice, unsigned key, unsigned count, unsigned slot)
{
   nir_shader *native = make_shader(region, slice, count, slot);
   nir_shader *rust = nir_shader_clone(NULL, native);
   uint8_t keys[MFCS_MAX_TEXTURES] = { [3] = key };
   char errors[2][128] = {0};
   struct lower_ctx original = {
      .tex_fmt = keys, .ib_w = region.stride, .err = errors[0], .err_size = sizeof(errors[0]),
   };
   struct lower_ctx port = original;
   port.err = errors[1];
   bool before = reference_lower_imageblock_flushes(native, &original, region.physical, 64, 24);
   bool after = lower_imageblock_flushes(rust, &port, region.physical, 64, 24);
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, native, false);
   nir_serialize(&b, rust, false);
   if (before != after || original.failed != port.failed || strcmp(errors[0], errors[1]) ||
       a.out_of_memory || b.out_of_memory || !a.size || a.size != b.size || memcmp(a.data, b.data, a.size)) {
      fprintf(stderr, "imageblock flush mismatch slice=%u key=%u count=%u slot=%u size=%ux%u stride=%u "
              "physical=%u coherent=%d source=%u status=%d/%d errors='%s'/'%s' bytes=%zu/%zu\n",
              slice, key, count, slot, region.width, region.height, region.stride, region.physical,
              region.coherent, region.source, before, after, errors[0], errors[1], a.size, b.size);
      exit(1);
   }
   ++cases;
   bytes += a.size;
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(native);
   ralloc_free(rust);
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const struct region regions[] = {
      {4, 4, 4, 16, true, CONSTANTS},    /* one pixel per thread, matching row stride */
      {3, 3, 8, 16, true, OFFSETS},      /* partial group, non-power-of-two width */
      {1, 7, 0, 16, true, CONSTANTS},    /* implicit row stride */
      {4, 8, 4, 16, true, OFFSETS},      /* parallel loop */
      {7, 4, 7, 16, false, CONSTANTS},   /* serial despite multiple threads */
      {0, 2, 4, 1, true, CONSTANTS},     /* zero width in a serial loop */
      {8, 0, 8, 16, true, CONSTANTS},    /* empty parallel region */
      {0, 3, 3, 8, true, DYNAMIC_WIDTH},
      {5, 0, 5, 8, true, DYNAMIC_HEIGHT},
      {0, 0, 7, 8, false, DYNAMIC_ALL},
      {UINT32_MAX, UINT32_MAX, 8, 16, true, CONSTANTS}, /* area > 32 bits */
   };
   unsigned formats = 0;
   for (unsigned key = 1; key <= UINT8_MAX; ++key) {
      const struct fmt_desc *f = pectin_texture_slot(key);
      if (!f || fmt_is_tmu_only(f))
         continue;
      ++formats;
      for (unsigned kind = 0; kind < 2; ++kind)
         for (unsigned width = 0; width < 2; ++width)
            for (unsigned channel = 0; channel < 4; ++channel)
               for (unsigned i = 0; i < ARRAY_SIZE(regions); ++i)
                  compare(regions[i], ib_slice_formats[kind][width][channel], key, 1, 3);
   }

   /* Preserve prior replacements when an error interrupts a batch. */
   const unsigned key = fmt_lookup(115)->key;
   const enum pipe_format valid = PIPE_FORMAT_R16G16B16A16_FLOAT;
   const enum pipe_format invalid = PIPE_FORMAT_R8G8B8A8_UNORM;
   compare(regions[0], valid, key, 0, 3);
   compare(regions[3], valid, key, 17, 3);
   compare(regions[3], invalid, key, 3, 3);
   compare(regions[3], valid, key, 3, 4);
   compare(regions[3], invalid, key, 3, MFCS_MAX_TEXTURES);
   mf_device_finish(&g_dev);
   printf("Imageblock flushes matched %u shaders over %u formats (%zu bytes)\n", cases, formats, bytes);
   return formats == 0;
}
