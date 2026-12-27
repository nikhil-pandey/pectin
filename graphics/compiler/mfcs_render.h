/* Private render pipeline and draw state shared with graphics-compiler. */
#ifndef PECTIN_MFCS_RENDER_H
#define PECTIN_MFCS_RENDER_H

#include "mfcs.h"
#include "mfv3d.h"

/* What is known of a value that a fragment function reads from a buffer. */
enum rp_value { RP_ANY, RP_ZERO, RP_ONE_FLOAT, RP_ONE_INT };
#define RP_MAX_FIELDS 128
struct rp_field {
   uint16_t offset;
   uint8_t buffer, bytes;
};

struct rp_wanted {
   uint8_t values[RP_MAX_FIELDS / 4];
   uint32_t draws;
};

_Static_assert(MFCS_MAX_BUFFERS == 31 && RP_MAX_FIELDS == 128, "fragment field limits");
_Static_assert(sizeof(struct rp_field) == 4 && _Alignof(struct rp_field) == 2 &&
               offsetof(struct rp_field, offset) == 0 && offsetof(struct rp_field, buffer) == 2 &&
               offsetof(struct rp_field, bytes) == 3, "rp_field");
_Static_assert(sizeof(struct rp_wanted) == 36 && _Alignof(struct rp_wanted) == 4 &&
               offsetof(struct rp_wanted, values) == 0 && offsetof(struct rp_wanted, draws) == 32, "rp_wanted");

/* Pass complete, initialized arrays. Only the translator records fields. Hold the pipeline lock for want. */
void pectin_render_record(struct rp_field fields[RP_MAX_FIELDS], uint32_t *count, uint64_t buffer,
                          uint64_t base, uint32_t bytes, uint8_t components);
uint8_t pectin_render_known(const struct rp_field fields[RP_MAX_FIELDS], uint32_t count,
                            const uint8_t key[RP_MAX_FIELDS / 4], uint64_t buffer, uint64_t offset, uint32_t bytes);
bool pectin_render_pack(const struct rp_field fields[RP_MAX_FIELDS], uint32_t count,
                        const uint32_t words[RP_MAX_FIELDS], uint8_t key[RP_MAX_FIELDS / 4]);
bool pectin_render_want(struct rp_wanted wanted[8], uint32_t *versions, const uint8_t key[RP_MAX_FIELDS / 4]);

/* The writer copies each range synchronously, including opaque function constant bytes. */
void pectin_render_share_key(const struct mfrp_pipeline_desc *d, void *context,
                             void (*put)(void *, const void *, size_t));

_Static_assert(MFRP_MAX_ATTRS == 16 && MFRP_MAX_RTS == 8, "pipeline key limits");
_Static_assert(sizeof(struct mfrp_vertex_attr) == 8 && _Alignof(struct mfrp_vertex_attr) == 4 &&
               offsetof(struct mfrp_vertex_attr, format) == 0 && offsetof(struct mfrp_vertex_attr, buffer) == 1 &&
               offsetof(struct mfrp_vertex_attr, offset) == 4, "mfrp_vertex_attr");
_Static_assert(sizeof(struct mfcs_constants) == 2064 && _Alignof(struct mfcs_constants) == 8 &&
               offsetof(struct mfcs_constants, set) == 0 && offsetof(struct mfcs_constants, bytes) == 16,
               "mfcs_constants");
_Static_assert(sizeof(struct mfrp_pipeline_desc) == 720 && _Alignof(struct mfrp_pipeline_desc) == 8 &&
               offsetof(struct mfrp_pipeline_desc, vs_bitcode) == 0 &&
               offsetof(struct mfrp_pipeline_desc, vs_size) == 8 &&
               offsetof(struct mfrp_pipeline_desc, vs_name) == 16 &&
               offsetof(struct mfrp_pipeline_desc, fs_bitcode) == 24 &&
               offsetof(struct mfrp_pipeline_desc, fs_size) == 32 &&
               offsetof(struct mfrp_pipeline_desc, fs_name) == 40 &&
               offsetof(struct mfrp_pipeline_desc, color) == 72 &&
               offsetof(struct mfrp_pipeline_desc, depth_format) == 168 &&
               offsetof(struct mfrp_pipeline_desc, stencil_format) == 172 &&
               offsetof(struct mfrp_pipeline_desc, sample_count) == 176 &&
               offsetof(struct mfrp_pipeline_desc, alpha_to_coverage) == 180 &&
               offsetof(struct mfrp_pipeline_desc, alpha_to_one) == 181 &&
               offsetof(struct mfrp_pipeline_desc, opengl) == 182 &&
               offsetof(struct mfrp_pipeline_desc, logic_op) == 183 &&
               offsetof(struct mfrp_pipeline_desc, has_sample_mask) == 184 &&
               offsetof(struct mfrp_pipeline_desc, sample_mask) == 185 &&
               offsetof(struct mfrp_pipeline_desc, sample_coverage) == 188 &&
               offsetof(struct mfrp_pipeline_desc, rasterization_enabled) == 192 &&
               offsetof(struct mfrp_pipeline_desc, has_vertex_desc) == 193 &&
               offsetof(struct mfrp_pipeline_desc, attr) == 196 &&
               offsetof(struct mfrp_pipeline_desc, layout) == 324 &&
               offsetof(struct mfrp_pipeline_desc, vs_constants) == 696 &&
               offsetof(struct mfrp_pipeline_desc, fs_constants) == 704 &&
               offsetof(struct mfrp_pipeline_desc, fs_config) == 712 &&
               offsetof(struct mfrp_pipeline_desc, topology_class) == 713, "mfrp_pipeline_desc");

struct pectin_position { float v[4]; };
struct pectin_transform { float m[16]; };
struct pectin_coverage {
   struct mf_rect rects[64];
   uint32_t count; /* zero if the draw cannot be bounded */
};

struct pectin_coverage pectin_render_coverage(struct pectin_transform matrix, uint32_t width, uint32_t height,
                                             uint32_t n, bool strip, const void *context,
                                             struct pectin_position (*read)(const void *, uint32_t));

_Static_assert(sizeof(struct pectin_position) == 16 && _Alignof(struct pectin_position) == 4 &&
               sizeof(struct pectin_transform) == 64 && _Alignof(struct pectin_transform) == 4,
               "position and transform");
_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12,
               "mf_rect");
_Static_assert(sizeof(struct pectin_coverage) == 1028 && _Alignof(struct pectin_coverage) == 4 &&
               offsetof(struct pectin_coverage, rects) == 0 && offsetof(struct pectin_coverage, count) == 1024,
               "pectin_coverage");

struct pectin_vertex_format {
   uint8_t kind, scaled, components;   /* zero components for unsupported formats */
};

struct pectin_vertex_binding {
   uint32_t stride, divisor;
   uint8_t buffers[5];   /* start each draw with all five entries zero */
   uint8_t slot;         /* UINT8_MAX if full */
   bool fresh;
};

struct pectin_shader_blend {
   uint8_t src_rgb, dst_rgb, op_rgb, src_a, dst_a, op_a;
};

enum {
   PECTIN_BLEND_HARDWARE,
   PECTIN_BLEND_SOFTWARE,
   PECTIN_BLEND_INVALID_XR,
   PECTIN_BLEND_INVALID_FACTOR_OR_OP,
};

struct pectin_shader_io {
   bool writes_layer, writes_point_size, reads_point_coord;
};

struct pectin_primitive {
   uint8_t kind, layer_prim, points;   /* kind is UINT8_MAX for unsupported primitives */
   bool restart;
};

struct pectin_vertex_format pectin_render_vertex_format(uint8_t metal);
struct pectin_vertex_binding pectin_render_binding(struct pectin_vertex_binding previous, uint8_t buffer,
                                                     struct mfrp_vertex_layout layout, uint32_t dynamic_stride);
uint8_t pectin_render_blend_mode(struct mfrp_color_desc color, uint32_t format, uint8_t index, bool msaa,
                                  bool alpha_to_one, bool blendable);
struct pectin_shader_blend pectin_render_shader_blend(struct mfrp_color_desc color);
struct mf_draw_rt pectin_render_target(struct mfrp_color_desc color, uint32_t format, bool software);
uint8_t rp_target_blend_factor(uint32_t format, uint8_t factor);
struct pectin_primitive pectin_render_predict(struct pectin_shader_io io, uint8_t topology);
struct pectin_primitive pectin_render_primitive(struct pectin_shader_io io, uint8_t metal, bool vertex_only,
                                                uint8_t fill, bool flip, uint8_t restart);
struct mf_stencil_face pectin_render_stencil(struct mfrp_stencil_face face, uint32_t reference);

_Static_assert(sizeof(((struct mf_fs_ms *)0)->blend[0]) == sizeof(struct pectin_shader_blend) &&
               offsetof(struct mf_fs_ms, blend[0].src_rgb) == offsetof(struct mf_fs_ms, blend) &&
               offsetof(struct mf_fs_ms, blend[0].dst_rgb) == offsetof(struct mf_fs_ms, blend) + 1 &&
               offsetof(struct mf_fs_ms, blend[0].op_rgb) == offsetof(struct mf_fs_ms, blend) + 2 &&
               offsetof(struct mf_fs_ms, blend[0].src_a) == offsetof(struct mf_fs_ms, blend) + 3 &&
               offsetof(struct mf_fs_ms, blend[0].dst_a) == offsetof(struct mf_fs_ms, blend) + 4 &&
               offsetof(struct mf_fs_ms, blend[0].op_a) == offsetof(struct mf_fs_ms, blend) + 5,
               "mf_fs_ms.blend");
_Static_assert(sizeof(struct pectin_vertex_format) == 3 && _Alignof(struct pectin_vertex_format) == 1 &&
               offsetof(struct pectin_vertex_format, kind) == 0 && offsetof(struct pectin_vertex_format, scaled) == 1 &&
               offsetof(struct pectin_vertex_format, components) == 2,
               "pectin_vertex_format");
_Static_assert(sizeof(struct mfrp_vertex_layout) == 12 && _Alignof(struct mfrp_vertex_layout) == 4 &&
               offsetof(struct mfrp_vertex_layout, stride) == 0 && offsetof(struct mfrp_vertex_layout, step_function) == 4 &&
               offsetof(struct mfrp_vertex_layout, step_rate) == 8,
               "mfrp_vertex_layout");
_Static_assert(sizeof(struct pectin_vertex_binding) == 16 && _Alignof(struct pectin_vertex_binding) == 4 &&
               offsetof(struct pectin_vertex_binding, stride) == 0 && offsetof(struct pectin_vertex_binding, divisor) == 4 &&
               offsetof(struct pectin_vertex_binding, buffers) == 8 && offsetof(struct pectin_vertex_binding, slot) == 13 &&
               offsetof(struct pectin_vertex_binding, fresh) == 14,
               "pectin_vertex_binding");
_Static_assert(sizeof(struct pectin_shader_blend) == 6 && _Alignof(struct pectin_shader_blend) == 1 &&
               offsetof(struct pectin_shader_blend, src_rgb) == 0 && offsetof(struct pectin_shader_blend, dst_rgb) == 1 &&
               offsetof(struct pectin_shader_blend, op_rgb) == 2 && offsetof(struct pectin_shader_blend, src_a) == 3 &&
               offsetof(struct pectin_shader_blend, dst_a) == 4 && offsetof(struct pectin_shader_blend, op_a) == 5,
               "pectin_shader_blend");
_Static_assert(sizeof(struct mfrp_color_desc) == 12 && _Alignof(struct mfrp_color_desc) == 4 &&
               offsetof(struct mfrp_color_desc, pixel_format) == 0 && offsetof(struct mfrp_color_desc, blend) == 4 &&
               offsetof(struct mfrp_color_desc, src_rgb) == 5 && offsetof(struct mfrp_color_desc, dst_rgb) == 6 &&
               offsetof(struct mfrp_color_desc, op_rgb) == 7 && offsetof(struct mfrp_color_desc, src_a) == 8 &&
               offsetof(struct mfrp_color_desc, dst_a) == 9 && offsetof(struct mfrp_color_desc, op_a) == 10 &&
               offsetof(struct mfrp_color_desc, write_mask) == 11,
               "mfrp_color_desc");
_Static_assert(sizeof(struct mf_draw_rt) == 8 && _Alignof(struct mf_draw_rt) == 1 &&
               offsetof(struct mf_draw_rt, blend) == 0 && offsetof(struct mf_draw_rt, src_rgb) == 1 &&
               offsetof(struct mf_draw_rt, dst_rgb) == 2 && offsetof(struct mf_draw_rt, mode_rgb) == 3 &&
               offsetof(struct mf_draw_rt, src_a) == 4 && offsetof(struct mf_draw_rt, dst_a) == 5 &&
               offsetof(struct mf_draw_rt, mode_a) == 6 && offsetof(struct mf_draw_rt, write_mask) == 7,
               "mf_draw_rt");
_Static_assert(sizeof(struct pectin_shader_io) == 3 && _Alignof(struct pectin_shader_io) == 1 &&
               offsetof(struct pectin_shader_io, writes_layer) == 0 && offsetof(struct pectin_shader_io, writes_point_size) == 1 &&
               offsetof(struct pectin_shader_io, reads_point_coord) == 2,
               "pectin_shader_io");
_Static_assert(sizeof(struct pectin_primitive) == 4 && _Alignof(struct pectin_primitive) == 1 &&
               offsetof(struct pectin_primitive, kind) == 0 && offsetof(struct pectin_primitive, layer_prim) == 1 &&
               offsetof(struct pectin_primitive, points) == 2 && offsetof(struct pectin_primitive, restart) == 3,
               "pectin_primitive");
_Static_assert(sizeof(struct mfrp_stencil_face) == 6 && _Alignof(struct mfrp_stencil_face) == 1 &&
               offsetof(struct mfrp_stencil_face, compare) == 0 && offsetof(struct mfrp_stencil_face, fail) == 1 &&
               offsetof(struct mfrp_stencil_face, depth_fail) == 2 && offsetof(struct mfrp_stencil_face, pass) == 3 &&
               offsetof(struct mfrp_stencil_face, read_mask) == 4 && offsetof(struct mfrp_stencil_face, write_mask) == 5,
               "mfrp_stencil_face");
_Static_assert(sizeof(struct mf_stencil_face) == 7 && _Alignof(struct mf_stencil_face) == 1 &&
               offsetof(struct mf_stencil_face, func) == 0 && offsetof(struct mf_stencil_face, fail_op) == 1 &&
               offsetof(struct mf_stencil_face, depth_fail_op) == 2 && offsetof(struct mf_stencil_face, pass_op) == 3 &&
               offsetof(struct mf_stencil_face, compare_mask) == 4 && offsetof(struct mf_stencil_face, write_mask) == 5 &&
               offsetof(struct mf_stencil_face, ref) == 6,
               "mf_stencil_face");

#endif
