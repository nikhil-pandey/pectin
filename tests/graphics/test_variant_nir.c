/* Compare the complete variant before hardware compilation, using the coarsening fixtures. */
#include "mfv3d.h"
static bool capture(struct mf_device *, struct nir_shader *, uint32_t, struct mf_compute_pipeline *, FILE *);
#define mf_compute_compile capture
#define main existing_main
#define PECTIN_COMPILER_COMPARISON 1
#include "test_coarsen_nir.c"
#undef PECTIN_COMPILER_COMPARISON
#undef main
#include "variant_reference.inc"
#undef mf_compute_compile

static struct blob *dest;
static uint32_t captured_mask;
static unsigned shaders, failures, hits, total, packed, offsets;
static size_t bytes;
static bool
capture(struct mf_device *dev, nir_shader *s, uint32_t tex32, struct mf_compute_pipeline *cp, FILE *log)
{
   if (!dest || dest->size)
      abort();
   captured_mask = tex32;
   nir_validate_shader(s, "capture");
   nir_serialize(dest, s, false);
   ralloc_free(s);
   return true;
}
static void
check(nir_shader *s, struct variant_key *key, unsigned number, bool tg)
{
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   struct mfcs_pipeline original = {.tmpl = s}, port = {.tmpl = s};
   char ae[512] = {0}, be[512] = {0};
   if (tg) {
      original.info.tg_buffer_mask = port.info.tg_buffer_mask = 0x40000005;
      key->tg_len[0] = 512;
      key->tg_len[2] = 64;
      key->tg_len[30] = 16;
   }
   if (key->ib_w) {
      original.info.imageblock_shared_base = port.info.imageblock_shared_base = 512;
      original.info.imageblock_pixel_bytes = port.info.imageblock_pixel_bytes = 4;
   }
   original.exact_tex_mask = port.exact_tex_mask = 0xffff & ~(1u << 3);
   dest = &a;
   struct variant *av = reference_get_variant(&original, key, ae, sizeof ae);
   uint32_t expected_mask = captured_mask;
   dest = &b;
   struct variant *bv = get_variant(&port, key, be, sizeof be);
   if ((av == NULL) != (bv == NULL) || strcmp(ae, be) || a.out_of_memory || b.out_of_memory || a.size != b.size ||
       (a.size && memcmp(a.data, b.data, a.size)) ||
       (av && (!a.size || captured_mask != expected_mask || av->uneven != bv->uneven ||
               av->nunits != bv->nunits || memcmp(av->units, bv->units, sizeof(av->units)) ||
               av->fetches.base != bv->fetches.base || av->fetches.other != bv->fetches.other))) {
      fprintf(stderr, "variant mismatch n=%u %u local %u %u %u status %d/%d bytes %zu/%zu err %s/%s\n", number,
              total, key->local[0], key->local[1], key->local[2], !!av, !!bv, a.size, b.size, ae, be);
      exit(1);
   }
   if (av) {
      ++shaders;
      bytes += a.size;
   } else
      ++failures;
   dest = NULL; /* Cached lookups must never compile a second time. */
   ae[0] = be[0] = 0;
   if (av != reference_get_variant(&original, key, ae, sizeof ae) ||
       bv != get_variant(&port, key, be, sizeof be) || strcmp(ae, be) || original.nvariants != 1 ||
       port.nvariants != 1)
      abort();
   ++hits;
   ++total;
   free(original.variants);
   free(port.variants);
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(s);
}

static nir_builder
shader(void)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, mf_nir_options(&g_dev), "tg");
   b.shader->info.workgroup_size[0] = 64;
   b.shader->info.workgroup_size[1] = 1;
   b.shader->info.workgroup_size[2] = 1;
   b.shader->info.shared_size = 1024;
   return b;
}

/* Include successful imageblock and texture lowering in addition to the
 * unsupported imageblock format exercised by the coarsening fixtures. */
static void
check_textures(void)
{
   const unsigned before = shaders;
   struct variant_key key = {.local = {64, 1, 1}, .whole = {64, 1, 1}};
   key.tex_fmt[3] = fmt_lookup(70)->key;
   for (unsigned raster = 0; raster < 2; ++raster) {
      nir_builder b = shader();
      nir_tex_instr *t = nir_tex_instr_create(b.shader, 2);
      t->op = nir_texop_txf;
      t->sampler_dim = GLSL_SAMPLER_DIM_2D;
      t->texture_index = t->sampler_index = 3;
      t->dest_type = nir_type_float32;
      t->coord_components = 2;
      t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, nir_imm_ivec2(&b, 0, 0));
      t->src[1] = nir_tex_src_for_ssa(nir_tex_src_lod, nir_imm_int(&b, 0));
      nir_def_init(&t->instr, &t->def, 4, 32);
      nir_builder_instr_insert(&b, &t->instr);
      save(&b, &t->def);
      key.raster_reads = raster << 3;
      check(b.shader, &key, raster, false);
   }
   nir_builder b = shader();
   key.raster_reads = 0;
   key.ib_w = key.ib_h = 8;
   nir_def *zero = nir_imm_int(&b, 0);
   nir_image_store(&b, nir_imm_int(&b, 3), nir_imm_ivec4(&b, 0, 0, 8, 8), zero,
                   nir_imm_ivec4(&b, 0, 0, 0, 0), zero, .image_dim = GLSL_SAMPLER_DIM_SUBPASS,
                   .format = PIPE_FORMAT_R16G16_FLOAT, .src_type = nir_type_uint32, .access = ACCESS_COHERENT);
   check(b.shader, &key, IMAGEBLOCK, false);
   if (shaders != before + 3)
      abort();
}

int
main(void)
{
   static struct mf_offline gpu;
   mf_offline_init(&gpu);
   if (!mf_device_init(&g_dev, &mf_offline_ops, &gpu))
      return 1;
   const uint32_t groups[][3] = {{1, 1, 1},  {8, 4, 1},   {8, 8, 4},   {11, 3, 5},
                                 {17, 8, 4}, {32, 16, 1}, {32, 32, 1}, {1025, 1, 1}};
   for (unsigned i = 0; i < ARRAY_SIZE(groups); i++) {
      for (unsigned scenario = 0; scenario < COUNT; scenario++) {
         for (unsigned flags = 0; flags < 8; flags++) {
            struct variant_key key = {.coarsened = i >= 4, .bounded = !!(flags & 1)};
            memcpy(key.local, groups[i], sizeof(groups[i]));
            memcpy(key.whole, groups[i], sizeof(groups[i]));
            if (flags & 2) {
               key.whole[0] += 1;
               key.whole[1] *= 2;
            }
            if (flags & 4) {
               key.ib_w = 16;
               key.ib_h = 8;
               key.tex_fmt[0] = fmt_lookup(70)->key;
            }
            check(make_shader(scenario, flags), &key, scenario, flags & 4);
         }
      }
   }
   unsigned widths[] = {1, 2, 3, 4, 5, 8, 16};
   for (unsigned j = 0; j < ARRAY_SIZE(widths); ++j) {
      unsigned width = widths[j];
      for (int offset = -68; offset < 136; offset++) {
         nir_builder b = shader();
         nir_def *v = nir_load_ubo(&b, width, 32, nir_imm_int(&b, MFCS_PARAM_UBO),
                                   nir_imm_int(&b, CS_PARAM_TG + offset), .align_mul = 1, .range = 4 * width);
         nir_store_ssbo(&b, v, nir_imm_int(&b, 1), nir_imm_int(&b, 0), .write_mask = nir_component_mask(width),
                        .align_mul = 4);
         nir_validate_shader(b.shader, "before placement");
         struct variant_key key = {.local = {64, 1, 1}, .whole = {64, 1, 1}};
         check(b.shader, &key, width, true);
         ++offsets;
      }
   }
   for (unsigned components = 1; components <= 4; components++) {
      for (unsigned bits = 16; bits <= 32; bits *= 2)
         for (unsigned alignment = 2; alignment <= 16; alignment *= 2)
            for (unsigned offset = 0; offset < alignment; offset += 2)
               for (unsigned base = 0; base < 4; base += 2)
                  for (unsigned mask = 1; mask <= nir_component_mask(components); mask++) {
                     nir_builder b = shader();
                     nir_def *p = nir_load_local_invocation_index(&b);
                     nir_def *v = nir_load_shared(&b, components, bits, p, .base = base, .align_mul = alignment,
                                                  .align_offset = offset);
                     nir_store_shared(&b, v, p, .base = base, .write_mask = mask, .align_mul = alignment,
                                      .align_offset = offset);
                     nir_validate_shader(b.shader, "before packing");
                     struct variant_key key = {.local = {64, 1, 1}, .whole = {64, 1, 1}};
                     check(b.shader, &key, components, false);
                     ++packed;
                  }
   }
   check_textures();
   unsigned masks = 0;
   for (unsigned format = 0; format < 256; format++) {
      uint8_t keys[16];
      for (unsigned slot = 0; slot < 16; slot++)
         keys[slot] = (uint8_t)(format + slot);
      for (unsigned n = 0; n < 256; n++) {
         uint32_t exact = n * 2654435761u, writes = (n % 3 == 0) ? 0x5012 : 0, raster = n % 5 == 0 ? 0x8821 : 0;
         uint32_t expected = writes | raster;
         for (unsigned slot = 0; slot < 16; slot++)
            if ((exact & (1u << slot)) && keys[slot] && tmu_inexact_format(pectin_texture_slot(keys[slot])))
               expected |= 1u << slot;
         if (expected != pectin_cs_forbidden(keys, exact, writes, raster))
            abort();
         ++masks;
      }
   }
   printf("PASS %u variants, %u serialized (%zu bytes), %u rejections, %u cache hits, %u packed, %u offsets, %u "
          "masks\n",
          total, shaders, bytes, failures, hits, packed, offsets, masks);
   mf_device_finish(&g_dev);
}
