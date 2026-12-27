/* Compare the complete fragment key, including the padding hashed for disk
 * lookup. The reference bodies are extracted from mfv3d_shader.c by Bazel. */
#include "mfv3d.h"
#include "shader_formats.h"
#include "mesa_shader.h"
#include <assert.h>
#include <string.h>

#define FRAG_RESULT_DATA0 4
#define BITFIELD64_BIT(b) (UINT64_C(1) << (b))
#define BITFIELD64_RANGE(b, n) ((BITFIELD64_BIT(n) - 1) << (b))

_Static_assert(sizeof(struct v3d_fs_key) == 296 && _Alignof(struct v3d_fs_key) == 4, "FS key");
_Static_assert(sizeof(struct mf_fs_ms) == 55, "sample state");
_Static_assert(sizeof(struct mf_shader) == 32 && sizeof(struct mf_render_pipeline) == 256, "render ABI");
_Static_assert(sizeof(struct mf_compute_pipeline) == 64 && sizeof(struct mf_fs_inputs) == 72, "compute and input ABI");

uint8_t pectin_test_fragment_key(struct v3d_fs_key *, uint64_t, uint32_t, bool, bool, uint32_t,
                                 const enum mf_format (*)[8], uint32_t, const struct mf_fs_ms *);

static void
compare(uint64_t written, uint32_t rt_mode, bool swap_rb, bool depth_only, uint32_t tex_32bit_mask,
        const enum mf_format rt_formats[8], uint32_t nrt, const struct mf_fs_ms *ms)
{
   struct shader {
      struct { uint64_t outputs_written; } info;
   } inputs = {{written}}, *fs = &inputs;
#include "shader_key.inc"

   struct v3d_fs_key rust;
   memset(&rust, 0xa5, sizeof(rust));
   uint8_t mask = pectin_test_fragment_key(&rust, written, rt_mode, swap_rb, depth_only,
                                          tex_32bit_mask, (const enum mf_format (*)[8])rt_formats, nrt, ms);
   assert(mask == rgb10a2_uint);
   assert(!memcmp(&rust, &fk, sizeof(fk)));
}

int
main(void)
{
   unsigned cases = 0;
   for (uint32_t f = 0; f <= MF_FORMAT_ASTC_12X12_SRGB + 1; f++) {
      enum mf_format formats[8];
      for (unsigned i = 0; i < 8; i++)
         formats[i] = (enum mf_format)(f + i);
      for (unsigned op = 0; op <= 17; op++) {
         struct mf_fs_ms ms = {
            .msaa = op & 1, .alpha_to_coverage = op & 2, .alpha_to_one = op & 4,
            .points = op & 8, .clip_distances = op % 9, .logic_op = op, .software_blend = op & 1,
         };
         for (unsigned i = 0; i < 8; i++) {
            ms.blend[i].src_rgb = i + 1;
            ms.blend[i].dst_rgb = i + 2;
            ms.blend[i].op_rgb = i % 5;
            ms.blend[i].src_a = i + 3;
            ms.blend[i].dst_a = i + 4;
            ms.blend[i].op_a = (i + 1) % 5;
         }
         const uint64_t outputs[] = {0, 1, 0x10, 0x550, 0xff0};
         for (unsigned i = 0; i < sizeof(outputs) / sizeof(*outputs); i++) {
            for (unsigned mode = 0; mode <= 2; mode++) {
               compare(outputs[i], mode, f & 1, f & 2, f << 24, formats, 0, &ms);
               cases++;
            }
            for (unsigned n = 1; n <= 8; n++) {
               compare(outputs[i], 0, false, false, f << 24, formats, n, &ms);
               cases++;
            }
         }
      }
   }
   printf("PASS %u fragment keys and RGB10A2 clamp masks\n", cases);
   return 0;
}
