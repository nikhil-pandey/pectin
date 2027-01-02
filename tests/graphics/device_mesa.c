#ifdef PECTIN_INTERVAL_TEST
/* The patched allocator has two file-local helpers and private graph fields.
 * Compile the exact sources in this workload only, outside the driver. */
#include "util/register_allocate.c"
#include "broadcom/compiler/vir_register_allocate.c"

__typeof__(&ra_test_adjacency_bit) const pectin_test_adjacent = ra_test_adjacency_bit;

bool pectin_test_dense(struct ra_graph *g) { return g->adjacency != NULL; }
unsigned pectin_test_neighbors(struct ra_graph *g, unsigned node) { return g->nodes[node].adjacency.size; }

void pectin_test_live_edges(struct ra_graph *g, unsigned count, int *start, int *end)
{
   struct v3d_device_info device = { .ver = 71 };
   struct v3d_compile compiler = {
      .devinfo = &device, .g = g, .num_temps = count,
      .temp_start = start, .temp_end = end,
   };
   add_live_edges(&compiler);
}
#else
/* Keep the pinned Mesa probe, fragment key layout and native job sizing helpers. */
#include "mfv3d.h"
#include "common/v3d_device_info.c"
#include "tests/graphics/shader_formats.h"
#include "mesa_shader.h"
#include <stddef.h>
#include <time.h>

_Static_assert(sizeof(struct v3d_fs_key) == 296 && _Alignof(struct v3d_fs_key) == 4, "FS key");
_Static_assert(sizeof(struct mf_fs_ms) == 55, "sample state");
_Static_assert(sizeof(struct mf_shader) == 32 && sizeof(struct mf_render_pipeline) == 256, "render ABI");
_Static_assert(sizeof(struct mf_compute_pipeline) == 64 && sizeof(struct mf_fs_inputs) == 72, "compute and input ABI");

/* The independent fragment key comparison writes these offsets directly. */
#define KEY_FIELD(field, offset) _Static_assert(offsetof(struct v3d_fs_key, field) == (offset), #field)
KEY_FIELD(base.sampler_is_32b, 0);
KEY_FIELD(base.is_last_geometry_stage, 4);
KEY_FIELD(is_points, 12);
KEY_FIELD(msaa, 16);
KEY_FIELD(sample_alpha_to_coverage, 17);
KEY_FIELD(sample_alpha_to_one, 18);
KEY_FIELD(software_blend, 20);
KEY_FIELD(cbufs, 22);
KEY_FIELD(swap_color_rb, 23);
KEY_FIELD(f32_color_rb, 24);
KEY_FIELD(norm_16, 25);
KEY_FIELD(snorm, 26);
KEY_FIELD(ucp_enables, 27);
KEY_FIELD(color_fmt[0].format, 28);
KEY_FIELD(color_fmt[0].swizzle, 32);
KEY_FIELD(blend[0].rgb_func, 92);
KEY_FIELD(blend[0].rgb_src_factor, 96);
KEY_FIELD(blend[0].rgb_dst_factor, 100);
KEY_FIELD(blend[0].alpha_func, 104);
KEY_FIELD(blend[0].alpha_src_factor, 108);
KEY_FIELD(blend[0].alpha_dst_factor, 112);
KEY_FIELD(logicop_func, 284);
#undef KEY_FIELD

_Static_assert(MF_FORMAT_ASTC_12X12_SRGB == 96 && MF_FORMAT_RGB10A2_UINT == 42 && MF_FORMAT_RGB9E5 == 58,
               "fragment format range");
_Static_assert(PIPE_LOGICOP_CLEAR == 0 && PIPE_LOGICOP_NOR == 1 && PIPE_LOGICOP_AND_INVERTED == 2 &&
               PIPE_LOGICOP_COPY_INVERTED == 3 && PIPE_LOGICOP_AND_REVERSE == 4 && PIPE_LOGICOP_INVERT == 5 &&
               PIPE_LOGICOP_XOR == 6 && PIPE_LOGICOP_NAND == 7 && PIPE_LOGICOP_AND == 8 && PIPE_LOGICOP_EQUIV == 9 &&
               PIPE_LOGICOP_NOOP == 10 && PIPE_LOGICOP_OR_INVERTED == 11 && PIPE_LOGICOP_COPY == 12 &&
               PIPE_LOGICOP_OR_REVERSE == 13 && PIPE_LOGICOP_OR == 14 && PIPE_LOGICOP_SET == 15,
               "pipe logic operations");

_Static_assert(ENOTTY == 25, "unsupported device request");
#ifdef __APPLE__
_Static_assert(CLOCK_UPTIME_RAW == 8, "Darwin uptime clock");
#else
_Static_assert(CLOCK_MONOTONIC == 1 && sizeof(struct timespec) == 16, "Linux monotonic clock");
#endif

#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#include "common/job_sizing.h"
#endif
