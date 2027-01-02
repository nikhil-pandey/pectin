/* Private render pipeline and draw state shared with graphics-compiler. */
#ifndef PECTIN_MFCS_RENDER_H
#define PECTIN_MFCS_RENDER_H

#include "mfcs.h"
#include "mfv3d.h"
#include <pthread.h>

/* A variant is compiled once, by whichever thread gets to it first: a
 * background compile thread (variants predicted at pipeline creation) or a
 * draw that needs it. Others wait for it (mfrp_pipeline.cond). */
enum rp_variant_state {
   RP_V_QUEUED,      /* waiting for a compile thread; a draw may take it over */
   RP_V_COMPILING,
   RP_V_DONE,        /* ok says whether it compiled */
};

enum rp_xlate {
   RP_X_DONE = 0,     /* translated (every pipeline made without defer_translation) */
   RP_X_PENDING,      /* not translated, not queued (made, or its queued job was cancelled) */
   RP_X_QUEUED,       /* waiting for a compile thread; mfrp_draw may take it over */
   RP_X_RUNNING,
   RP_X_FAILED,       /* xlate_err says why */
};

/* Once published, update under the pipeline lock. Close drops the
 * application claim before removal from the shared pipeline list.
 * Release drops the corresponding reference after unlocking that list. */
struct pectin_pipeline_refs {
   uint32_t total, creators;
   bool destroyed;
};
_Static_assert(sizeof(struct pectin_pipeline_refs) == 12 && _Alignof(struct pectin_pipeline_refs) == 4 &&
               offsetof(struct pectin_pipeline_refs, total) == 0 && offsetof(struct pectin_pipeline_refs, creators) == 4 &&
               offsetof(struct pectin_pipeline_refs, destroyed) == 8, "pipeline references");

enum { RP_V_MISSING = 3 };
_Static_assert(RP_X_DONE == 0 && RP_X_PENDING == 1 && RP_X_QUEUED == 2 && RP_X_RUNNING == 3 && RP_X_FAILED == 4,
               "translation states");
_Static_assert(RP_V_QUEUED == 0 && RP_V_COMPILING == 1 && RP_V_DONE == 2 && RP_V_MISSING == 3, "variant states");

struct rp_key;
struct pectin_lifetime_ops;
struct pectin_pipeline_jobs;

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

_Static_assert(MFRP_MAX_CONFIG == 64 && RP_ANY == 0 && RP_ZERO == 1 && RP_ONE_FLOAT == 2 && RP_ONE_INT == 3,
               "fragment specialization");

/* Serialized stage sizes precede the two native mf_air_info records.
 * Payload size excludes this header and both records. */
struct pectin_template_header {
   uint32_t vs_size, fs_size, varying_count, reserved;
};
_Static_assert(sizeof(struct pectin_template_header) == 16 && _Alignof(struct pectin_template_header) == 4 &&
               offsetof(struct pectin_template_header, vs_size) == 0 &&
               offsetof(struct pectin_template_header, fs_size) == 4 &&
               offsetof(struct pectin_template_header, varying_count) == 8 &&
               offsetof(struct pectin_template_header, reserved) == 12, "template header");

/* The registry owns a read-only Rust allocation. */
struct pectin_pipeline_key {
   const uint8_t *b;
   size_t n, cap;
};
_Static_assert(sizeof(struct pectin_pipeline_key) == 24 && _Alignof(struct pectin_pipeline_key) == 8 &&
               offsetof(struct pectin_pipeline_key, n) == 8 && offsetof(struct pectin_pipeline_key, cap) == 16,
               "pipeline key allocation");

_Static_assert(sizeof(int) == 4 && _Alignof(int) == 4 &&
               sizeof(enum rp_variant_state) == 4 && _Alignof(enum rp_variant_state) == 4 &&
               RP_V_QUEUED == 0 && RP_V_COMPILING == 1 && RP_V_DONE == 2, "pipeline states");
struct pectin_pipeline_jobs {
   pthread_mutex_t *mutex;
   pthread_cond_t *condition;
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(pthread_t) == sizeof(uintptr_t) && _Alignof(pthread_t) == _Alignof(uintptr_t),
               "compiler worker identifier");
_Static_assert(sizeof(struct pectin_pipeline_jobs) == 24 && _Alignof(struct pectin_pipeline_jobs) == 8 &&
               offsetof(struct pectin_pipeline_jobs, mutex) == 0 && offsetof(struct pectin_pipeline_jobs, condition) == 8 &&
               offsetof(struct pectin_pipeline_jobs, log) == 16, "pectin_pipeline_jobs");

/* The pipeline lock lends the reference counts exclusively through unlock.
 * The registry pins its list and immutable keys. Lock the device only after
 * removing a pipeline and dropping the last reference, or on creation failure.
 * Retire variants only after all deferred GPU work has drained. */
struct pectin_lifetime_ops {
   const struct pectin_pipeline_jobs *jobs;
   void *registry_lock;
   struct mfrp_pipeline **registry;
};
_Static_assert(sizeof(struct pectin_lifetime_ops) == 24 && _Alignof(struct pectin_lifetime_ops) == 8 &&
               offsetof(struct pectin_lifetime_ops, jobs) == 0 &&
               offsetof(struct pectin_lifetime_ops, registry_lock) == 8 &&
               offsetof(struct pectin_lifetime_ops, registry) == 16, "pectin_lifetime_ops");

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
               offsetof(struct mfrp_pipeline_desc, vs_linked) == 48 &&
               offsetof(struct mfrp_pipeline_desc, fs_linked) == 56 &&
               offsetof(struct mfrp_pipeline_desc, vs_linked_count) == 64 &&
               offsetof(struct mfrp_pipeline_desc, fs_linked_count) == 68 &&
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
               offsetof(struct mfrp_pipeline_desc, topology_class) == 713 &&
               offsetof(struct mfrp_pipeline_desc, defer_translation) == 714, "mfrp_pipeline_desc");

_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12,
               "mf_rect");

struct pectin_shader_blend {
   uint8_t src_rgb, dst_rgb, op_rgb, src_a, dst_a, op_a;
};

_Static_assert(MFRP_STRIDE_DYNAMIC == UINT32_MAX, "dynamic vertex stride");
_Static_assert(MFRP_MAX_RTS == 8 && MF_MAX_RTS == 8 && MFRP_MAX_ATTRS == 16 && sizeof(enum mf_format) == 4,
               "draw target and attribute arrays");
_Static_assert(sizeof(struct mfrp_stage_bindings) == 4752 && _Alignof(struct mfrp_stage_bindings) == 8 &&
               offsetof(struct mfrp_stage_bindings, buffers) == 0 &&
               offsetof(struct mfrp_stage_bindings, textures) == 1488 &&
               offsetof(struct mfrp_stage_bindings, samplers) == 4432,
               "mfrp_stage_bindings");
_Static_assert(sizeof(struct mfrp_draw_state) == 9760 && _Alignof(struct mfrp_draw_state) == 8 &&
               offsetof(struct mfrp_draw_state, pipeline) == 0 &&
               offsetof(struct mfrp_draw_state, vs) == 8 && offsetof(struct mfrp_draw_state, fs) == 4760 &&
               offsetof(struct mfrp_draw_state, viewport) == 9512 &&
               offsetof(struct mfrp_draw_state, has_scissor) == 9560 &&
               offsetof(struct mfrp_draw_state, scissor) == 9564 && offsetof(struct mfrp_draw_state, cull_mode) == 9580 &&
               offsetof(struct mfrp_draw_state, winding) == 9581 &&
               offsetof(struct mfrp_draw_state, depth_compare) == 9582 &&
               offsetof(struct mfrp_draw_state, depth_write) == 9583 &&
               offsetof(struct mfrp_draw_state, stencil_enabled) == 9584 &&
               offsetof(struct mfrp_draw_state, stencil_front) == 9585 &&
               offsetof(struct mfrp_draw_state, stencil_back) == 9591 &&
               offsetof(struct mfrp_draw_state, stencil_ref_front) == 9600 &&
               offsetof(struct mfrp_draw_state, stencil_ref_back) == 9604 &&
               offsetof(struct mfrp_draw_state, has_blend_color) == 9608 &&
               offsetof(struct mfrp_draw_state, blend_color) == 9612 &&
               offsetof(struct mfrp_draw_state, depth_bias) == 9628 &&
               offsetof(struct mfrp_draw_state, depth_slope) == 9632 &&
               offsetof(struct mfrp_draw_state, depth_clamp) == 9636 &&
               offsetof(struct mfrp_draw_state, depth_bias_clamp) == 9640 &&
               offsetof(struct mfrp_draw_state, depth_bounds) == 9644 &&
               offsetof(struct mfrp_draw_state, depth_bounds_min) == 9648 &&
               offsetof(struct mfrp_draw_state, depth_bounds_max) == 9652 &&
               offsetof(struct mfrp_draw_state, raster_fragment_mask) == 9656 &&
               offsetof(struct mfrp_draw_state, fs_config_size) == 9660 &&
               offsetof(struct mfrp_draw_state, fs_config) == 9661 &&
               offsetof(struct mfrp_draw_state, fs_values) == 9725 &&
               offsetof(struct mfrp_draw_state, used) == 9728 && offsetof(struct mfrp_draw_state, used_count) == 9736 &&
               offsetof(struct mfrp_draw_state, visibility) == 9740 &&
               offsetof(struct mfrp_draw_state, fill_mode) == 9744 &&
               offsetof(struct mfrp_draw_state, provoking_last) == 9745 &&
               offsetof(struct mfrp_draw_state, restart) == 9746 &&
               offsetof(struct mfrp_draw_state, line_width) == 9748 &&
               offsetof(struct mfrp_draw_state, point_size) == 9752 &&
               offsetof(struct mfrp_draw_state, flip_point_coord) == 9756 &&
               offsetof(struct mfrp_draw_state, stencil_step) == 9757,
               "mfrp_draw_state");
_Static_assert(sizeof(struct mfrp_draw) == 80 && _Alignof(struct mfrp_draw) == 8 &&
               offsetof(struct mfrp_draw, primitive) == 0 && offsetof(struct mfrp_draw, vertex_start) == 4 &&
               offsetof(struct mfrp_draw, vertex_count) == 8 && offsetof(struct mfrp_draw, instance_count) == 12 &&
               offsetof(struct mfrp_draw, base_instance) == 16 && offsetof(struct mfrp_draw, indexed) == 20 &&
               offsetof(struct mfrp_draw, index_type) == 21 && offsetof(struct mfrp_draw, index) == 24 &&
               offsetof(struct mfrp_draw, base_vertex) == 72,
               "mfrp_draw");

_Static_assert(sizeof(((struct mf_fs_ms *)0)->blend[0]) == sizeof(struct pectin_shader_blend) &&
               offsetof(struct mf_fs_ms, blend[0].src_rgb) == offsetof(struct mf_fs_ms, blend) &&
               offsetof(struct mf_fs_ms, blend[0].dst_rgb) == offsetof(struct mf_fs_ms, blend) + 1 &&
               offsetof(struct mf_fs_ms, blend[0].op_rgb) == offsetof(struct mf_fs_ms, blend) + 2 &&
               offsetof(struct mf_fs_ms, blend[0].src_a) == offsetof(struct mf_fs_ms, blend) + 3 &&
               offsetof(struct mf_fs_ms, blend[0].dst_a) == offsetof(struct mf_fs_ms, blend) + 4 &&
               offsetof(struct mf_fs_ms, blend[0].op_a) == offsetof(struct mf_fs_ms, blend) + 5,
               "mf_fs_ms.blend");
_Static_assert(sizeof(struct mfrp_vertex_layout) == 12 && _Alignof(struct mfrp_vertex_layout) == 4 &&
               offsetof(struct mfrp_vertex_layout, stride) == 0 && offsetof(struct mfrp_vertex_layout, step_function) == 4 &&
               offsetof(struct mfrp_vertex_layout, step_rate) == 8,
               "mfrp_vertex_layout");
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

_Static_assert(MF_CULL_NONE == 0 && MF_CULL_FRONT == 1 && MF_CULL_BACK == 2 &&
               MF_INDEX_U16 == 0 && MF_INDEX_U32 == 1, "raster encodings");

#endif
